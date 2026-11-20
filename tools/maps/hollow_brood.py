"""Authors The Hollow Brood (Prologue, Mission One) in the Enchanted Forest (D194) through
the editor's MCP tools, so everything it makes is ordinary editable content: blocks, outlines,
rivers, ramps, paint, patches, scatter, placed scenery, units and the mission section.

A guided night walk (384 cells, x east, z south, playable 32-352). The colony's lantern road
follows a stream upstream to its source, the Hollow:
- the start by a lily pool in the south-west; the road runs north up the stream's west bank
  past the mushroom glade and the junction to the old webs (north-west) and the burrow;
- the road fords the stream, lanterns either side, and climbs the east bank past the sap
  spring (a spur to the beetle wreck) to the falls, where the Hollow's water drops out of a
  cleft into the sick pool;
- a ramp beside the falls climbs onto the rim, which curls round the sunken Hollow's south
  and east; the Moonlit Hollow hides on the rim's tip above the falls, the hornets on a ledge
  off its south, the survivors' chamber behind rubble off its east;
- one ramp down at the north-east end into the Hollow, where Ashka waits by the deep pool.
The lanterns burn warm to the ford, gutter past it and are out on the rim.

Run with your own server up (`CANOPY_MCP_PORT=7473 ./target/release/canopy mcp --data "$PWD"`,
the same variable for this client): `CANOPY_MCP_PORT=7473 python3 tools/maps/hollow_brood.py`.
`--terrain` stops after the ground and saves a picture (PICTURE)."""
import json, math, os, random, shutil, struct, sys, time, zlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'hollow-brood'
SIZE = 384
B = 32
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PACKAGE = os.path.join(ROOT, 'base', 'campaigns', 'vanguard.utcc', 'missions', M + '.utcm')
D = f'campaigns/vanguard.utcc/missions/{M}.utcm/map.json'
SC = f'campaigns/vanguard.utcc/missions/{M}.utcm/scenery.json'
TAU = math.tau


def blob(cx, cz, r, n=28, squash=1.0, wobble=0.08, seed=0, turn=0.0):
    """A wobbling closed curve round (cx, cz)."""
    out = []
    for k in range(n):
        a = k * TAU / n
        w = 1 + wobble * math.sin(3 * a + seed) + 0.5 * wobble * math.cos(5 * a + 2 * seed) \
            + 0.25 * wobble * math.sin(7 * a + 3 * seed)
        x, z = r * w * math.cos(a), r * squash * w * math.sin(a)
        c, s = math.cos(turn), math.sin(turn)
        out.append([round(cx + x * c - z * s, 2), round(cz + x * s + z * c, 2)])
    return out


def polar(cx, cz, r, deg):
    a = math.radians(deg)
    return [round(cx + r * math.cos(a), 2), round(cz + r * math.sin(a), 2)]


def arc(cx, cz, r, a0, a1, n, wobble=0.0, seed=0):
    """Points from angle a0 to a1 (degrees; 0 east, 90 south), radius wobbling a little."""
    out = []
    for k in range(n + 1):
        t = k / n
        a = a0 + (a1 - a0) * t
        w = 1 + wobble * math.sin(math.radians(a) * 5 + seed) * (1 if 0 < k < n else 0)
        out.append(polar(cx, cz, r * w, a))
    return out


def smooth(points, n=6):
    """A Catmull-Rom line through points, n samples a stretch."""
    p = [points[0]] + points + [points[-1]]
    out = []
    for i in range(1, len(p) - 2):
        p0, p1, p2, p3 = p[i - 1], p[i], p[i + 1], p[i + 2]
        for k in range(n):
            t = k / n
            out.append([round(0.5 * ((2 * p1[j]) + (-p0[j] + p2[j]) * t + (2 * p0[j] - 5 * p1[j] + 4 * p2[j] - p3[j]) * t * t
                                     + (-p0[j] + 3 * p1[j] - 3 * p2[j] + p3[j]) * t ** 3), 2) for j in (0, 1)])
    out.append(list(points[-1]))
    return out


# ---------------------------------------------------------------------------------------
# The places.

H = (258, 100)               # the Hollow's middle
HOLLOW_R = 46                # its floor (level 2)
RIM_IN, RIM_OUT = 40, 74     # the rim, south and east of it
RIM_LEVEL = 5                # 15 m: 12 m over the lowland, 6 m over the Hollow's floor
HOLLOW_LEVEL = 3             # 9 m: its stream falls 6 m out of the cleft
RIM_FROM, RIM_TO = 148, -48  # the rim's angles: from its tip above the falls round to the north-east
ROCK_FROM, ROCK_TO = 166, 312
CLEFT = 156                  # where the Hollow's stream falls out to the lowland

START = (60, 312)
LILY = (98, 330)             # the lily pool the stream ends in
MUSHROOMS = (94, 262)
JUNCTION = (106, 232)
WEBS = (60, 172)
BURROW = (62, 112)
FORD = (138, 208)
SPRING = (178, 226)
WRECK = (226, 262)
SICK = polar(*H, 78, 154)   # the plunge pool at the falls' foot
HORNETS = polar(*H, 82, 62)
CHAMBER_A = 24              # the survivors' chamber, off the rim's east side behind a neck
CHAMBER = polar(*H, 91, CHAMBER_A)
RUBBLE_ROT = 90
SECRET = polar(*H, 63, -62)   # a ledge cut into the rock past the rim's end
RAMP = 140                  # the climb onto the rim, beside the falls
RAMP_FOOT = polar(*H, 116, RAMP)
FALLS = (184, 154)          # the clearing round the sick pool and the ramp's foot

# The road, start to the ramp's foot; on the rim, the walk to the way down.
ROAD = [list(START), [84, 292], list(MUSHROOMS), [100, 246], list(JUNCTION), [120, 216], list(FORD),
        [154, 198], list(RAMP_FOOT)]
RIM_ROAD = arc(*H, 57, RAMP - 6, -40, 16)
CLIMB = [list(RAMP_FOOT), polar(*H, 92, RAMP), polar(*H, RIM_OUT - 4, RAMP), polar(*H, 60, RAMP - 4)]
PATHS = [
    [list(JUNCTION), [84, 208], [70, 190], list(WEBS)],
    [list(WEBS), [56, 148], [58, 128], list(BURROW)],
    [[162, 198], [172, 212], list(SPRING), [196, 240], [210, 252], list(WRECK)],
    [polar(*H, 60, 70), polar(*H, 76, 64), list(HORNETS)],
    [polar(*H, 60, CHAMBER_A), polar(*H, 76, CHAMBER_A), list(CHAMBER)],
]
# The stream: out of the deep pool, over the falls, down to the lily pool and away south.
POOL = (244, 100)
NEST = (238, 74)           # the brood's nest, at the Hollow's back
STREAM_UP = [[250, 102], [236, 108], polar(*H, 47, CLEFT), polar(*H, 49, CLEFT)]
STREAM = [polar(*H, 52, CLEFT), list(SICK), [176, 146], [158, 168], [146, 188], [142, 199], list(FORD),
          [135, 217], [130, 230],
          [120, 256], [112, 288], list(LILY), [104, 372]]


SURFACE = 2.66
STREAM_WIDTHS = [12, 16, 11, 11, 11, 11, 11, 11, 11, 11, 12, 18, 10]
FORD_TURN = math.degrees(math.atan2(217 - 199, 135 - 142)) - 90   # the ford's long axis, across the flow


def band(line, widths, n=5):
    """A closed band round a line, its width eased between the points' widths."""
    left, right = [], []
    pts = smooth(line, n)
    for k, p in enumerate(pts):
        seg = min(k / n, len(widths) - 1.001)
        i0 = int(seg)
        w = widths[i0] + (widths[min(i0 + 1, len(widths) - 1)] - widths[i0]) * (seg - i0)
        a = pts[max(k - 1, 0)]
        b = pts[min(k + 1, len(pts) - 1)]
        dx, dz = b[0] - a[0], b[1] - a[1]
        d = math.hypot(dx, dz) or 1
        nx, nz = -dz / d, dx / d
        left.append([round(p[0] + nx * w / 2, 2), round(p[1] + nz * w / 2, 2)])
        right.append([round(p[0] - nx * w / 2, 2), round(p[1] - nz * w / 2, 2)])
    return left[::2] + right[::-1][::2]


def share_at(points, target):
    """The share (0-1) of a closed curve's length at its point nearest target."""
    ring = points + [points[0]]
    lengths = [math.hypot(b[0] - a[0], b[1] - a[1]) for a, b in zip(ring, ring[1:])]
    total, run, best = sum(lengths), 0.0, (1e9, 0.0)
    for (a, b), l in zip(zip(ring, ring[1:]), lengths):
        for k in range(10):
            t = k / 10
            x, z = a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t
            d = math.hypot(x - target[0], z - target[1])
            if d < best[0]:
                best = (d, (run + l * t) / total)
        run += l
    return best[1]


def lip(r, a0, a1, n):
    """Points round the Hollow at `r` on its own squashed shape, a0 to a1 degrees."""
    return [[round(H[0] + r * math.cos(math.radians(a0 + (a1 - a0) * k / n)), 2),
             round(H[1] + 0.9 * r * math.sin(math.radians(a0 + (a1 - a0) * k / n)), 2)] for k in range(n + 1)]


def horseshoe(r0, r1, a0, a1, n=20, wobble=0.04, seed=0):
    return arc(*H, r1, a0, a1, n, wobble, seed) + arc(*H, r0, a1, a0, n, 0.0, seed)


def terrain(c):
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)

    if call('map_outlines', op='list')['outlines']:
        raise SystemExit('The map has outlines: rebuild from a fresh server with the terrain files removed.')
    call('map_blocks', op='flat')
    call('map_blocks', op='paint', **{'from': [-15.9, -15.9]}, to=[SIZE + 15.9, SIZE + 15.9], kind='wall')
    # The open ground: the road's corridor, its clearings and the side paths.
    call('map_blocks', op='paint', points=smooth(ROAD), radius=10, kind='ground')
    for path in PATHS[:3]:
        call('map_blocks', op='paint', points=smooth(path), radius=7, kind='ground')
    for (x, z), r, seed in ((START, 22, 1), (LILY, 20, 2), (MUSHROOMS, 17, 3), (WEBS, 18, 4), (BURROW, 12, 5),
                            (FORD, 18, 6), (SPRING, 13, 7), (WRECK, 17, 8), (SICK, 16, 9), (FALLS, 24, 14), (RAMP_FOOT, 18, 10)):
        call('map_blocks', op='paint', points=blob(x, z, r, n=18, seed=seed, wobble=0.12), fill=True, kind='ground')

    # An apron of open ground under the rim's south-west face, for the ramp's flanks.
    call('map_blocks', op='paint', points=arc(*H, 86, RAMP - 30, RAMP + 8, 10), radius=13, kind='ground')
    call('map_blocks', op='paint', points=blob(*polar(*H, 96, RAMP), 21, n=18, seed=15, wobble=0.08), fill=True,
         kind='ground')
    # The rim (level 3) round the Hollow's south and east, the rock (level 5) round its
    # north and west, the cleft between them where the stream falls; the Hollow's floor
    # (level 2) over both.
    rim = call('map_outlines', op='create', points=horseshoe(RIM_IN, RIM_OUT, RIM_FROM, RIM_TO, seed=1),
               level=RIM_LEVEL, kind='ground')['id']
    for at, r, seed in ((HORNETS, 13, 11), (CHAMBER, 11, 12)):
        call('map_outlines', op='create', points=blob(at[0], at[1], r, n=14, seed=seed, wobble=0.1), level=RIM_LEVEL,
             kind='ground')
    call('map_outlines', op='create', points=[polar(*H, 70, CHAMBER_A - 3.3), polar(*H, 84, CHAMBER_A - 2.7),
                                              polar(*H, 84, CHAMBER_A + 2.7), polar(*H, 70, CHAMBER_A + 3.3)],
         level=RIM_LEVEL, kind='ground', sharp=[0, 1, 2, 3])
    call('map_outlines', op='create', points=horseshoe(RIM_IN, 96, ROCK_FROM, ROCK_TO, seed=2), level=7,
         kind='closed')
    # The Moonlit Hollow: a ledge cut into the rock past the rim's end, its neck a narrow
    # shelf behind the trees.
    call('map_outlines', op='create', points=blob(*SECRET, 10, n=14, seed=13, wobble=0.1), level=RIM_LEVEL,
         kind='ground')
    call('map_outlines', op='create', points=arc(*H, 66, -40, -60, 5) + arc(*H, 58, -60, -40, 5), level=RIM_LEVEL,
         kind='ground')
    hollow = call('map_outlines', op='create', points=blob(*H, HOLLOW_R, n=32, squash=0.9, seed=3, wobble=0.06),
                  level=HOLLOW_LEVEL, kind='ground')['id']
    call('map_outlines', op='create', points=blob(*POOL, 15, n=20, squash=0.8, seed=4, wobble=0.15), level=HOLLOW_LEVEL,
         kind='water', surface=8.7, depth=1.8)

    shapes = {o['id']: o['points'] for o in call('map_outlines', op='list')['outlines']}
    for kw, target in ((dict(id=rim, width=18, length=36), polar(*H, RIM_OUT, RAMP)),
                       (dict(id=hollow, direction='in', width=14, length=20), polar(*H, HOLLOW_R, -36))):
        share = share_at(shapes[kw['id']], target)
        done = False
        for edges in ('natural', 'straight'):
            for nudge in (0, 0.01, -0.01, 0.02, -0.02, 0.03, -0.03):
                try:
                    call('map_outlines', op='add_ramp', at=round((share + nudge) % 1, 4), edges=edges, **kw)
                    print('ramp', kw['id'], edges, 'at', round(share + nudge, 3))
                    done = True
                    break
                except RuntimeError:
                    pass
            if done:
                break
        if not done:
            raise SystemExit(f'no ramp on {kw["id"]}')

    # The stream: a river out of the deep pool and over the falls into the sick pool; below
    # it a lake drawn as a band (smooth banks), wading-deep at the ford, wide at the lily pool.
    call('map_rivers', op='create', points=STREAM_UP + [polar(*H, 53, CLEFT), list(SICK)],
         width=[7, 8, 9, 9, 10, 12], depth=[0.8, 0.8, 0.6, 0.6, 1.0, 1.2], surface=[8.75, 8.72, 8.7, 2.8, 2.72, 2.68])
    call('map_outlines', op='create', points=blob(*SICK, 12, n=16, seed=21, wobble=0.15), level=1, kind='water',
         surface=SURFACE, depth=1.6)
    call('map_outlines', op='create', points=band(STREAM[1:], STREAM_WIDTHS[1:]), level=1, kind='water',
         surface=SURFACE, depth=1.1)
    call('map_outlines', op='create', points=blob(*LILY, 13, n=18, squash=0.75, seed=22, wobble=0.12, turn=0.3),
         level=1, kind='water', surface=SURFACE, depth=0.8)
    call('map_outlines', op='create', points=blob(*FORD, 13, n=16, squash=0.8, seed=23, wobble=0.05,
                                                   turn=math.radians(FORD_TURN)),
         level=1, kind='water', surface=SURFACE, depth=0.3)


# ---------------------------------------------------------------------------------------
# Dressing: ordinary content (patches, scatter strokes, paint, placed scenery).

from silver_lake import Ground, noise, _hash, near_line, weather   # the saved grids, read the same way

EARTH, STONE, MOSS, LITTER, PEBBLES, PAVING = 1, 2, 4, 6, 7, 8
SCENERY = []
drng = random.Random(19)


def put(asset, x, z, yaw=None, scale=1.0, **extra):
    if '.' not in asset:
        asset = 'scenery.ancient.' + asset
    o = {'id': f'dress.{len(SCENERY)}', 'asset': asset, 'x': round(x, 2), 'z': round(z, 2),
         'yaw': round(drng.uniform(0, TAU) if yaw is None else yaw, 3), 'scale': round(scale, 3)}
    o.update(extra)
    SCENERY.append(o)


def loops(mask, w, h, step):
    """The boundaries of the True cells of a w x h mask (cells `step` metres, the grid's origin
    at -16), as closed rings of world points, the True side on the left."""
    edges = {}
    def m(i, j):
        return 0 <= i < w and 0 <= j < h and mask[j * w + i]
    for j in range(h):
        for i in range(w):
            if not m(i, j):
                continue
            if not m(i, j - 1): edges[(i, j)] = (i + 1, j)
            if not m(i + 1, j): edges[(i + 1, j)] = (i + 1, j + 1)
            if not m(i, j + 1): edges[(i + 1, j + 1)] = (i, j + 1)
            if not m(i - 1, j): edges[(i, j + 1)] = (i, j)
    rings = []
    while edges:
        start, nxt = edges.popitem()
        ring = [start]
        cur = nxt
        while cur != start and cur in edges:
            ring.append(cur)
            cur = edges.pop(cur)
        if len(ring) >= 4:
            rings.append([[-16 + p[0] * step, -16 + p[1] * step] for p in ring])
    return rings


def simplify(ring, tolerance):
    """Ramer-Douglas-Peucker over a closed ring."""
    def rdp(pts):
        if len(pts) < 3:
            return pts
        (ax, az), (bx, bz) = pts[0], pts[-1]
        dx, dz = bx - ax, bz - az
        n = math.hypot(dx, dz) or 1e-9
        far, at = -1, 0
        for k in range(1, len(pts) - 1):
            d = abs((pts[k][0] - ax) * dz - (pts[k][1] - az) * dx) / n
            if d > far:
                far, at = d, k
        if far <= tolerance:
            return [pts[0], pts[-1]]
        return rdp(pts[:at + 1])[:-1] + rdp(pts[at:])
    half = len(ring) // 2
    out = rdp(ring[:half + 1])[:-1] + rdp(ring[half:] + [ring[0]])[:-1]
    return [[round(x, 1), round(z, 1)] for x, z in out]


def forest_rings(ground, step=2):
    """The closed forest floor and rock (not water) as rings, sampled every `step` metres."""
    w = h = (SIZE + 32) // step
    mask = []
    for j in range(h):
        for i in range(w):
            x, z = -16 + (i + 0.5) * step, -16 + (j + 0.5) * step
            mask.append(ground.depth(x, z) > 0 and not ground.wet(x, z))
    return [simplify(r, 0.9) for r in loops(mask, w, h, step) if len(r) > 8]


ROAD_LINE = smooth(ROAD)
PATH_LINES = [smooth(p) for p in PATHS]
PLACES = [START, LILY, MUSHROOMS, JUNCTION, WEBS, BURROW, FORD, SPRING, WRECK, SICK, HORNETS, CHAMBER, SECRET,
          RAMP_FOOT, FALLS, H]


def on_way(x, z, r):
    return near_line(x, z, [ROAD_LINE, RIM_ROAD, CLIMB], r) or near_line(x, z, PATH_LINES, r * 0.7)


def dress_frame(c, ground):
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)
    for p in call('map_patch', op='list').get('patches', []):
        call('map_patch', op='delete', id=p['id'])
    rings = forest_rings(ground)
    square = [[-16, -16], [SIZE + 16, -16], [SIZE + 16, SIZE + 16], [-16, SIZE + 16]]
    print(len(rings), 'forest rings')
    call('map_patch', op='create', recipe='patch.ancient-grove', outline=rings, seed=3, density=2.6)


def clumps(c, ground):
    """Doodads crowd the forest's edge along the road and paths, the way itself left clear."""
    cr = random.Random(55)
    made = 0
    def scatter(set_id, q, r, density, scale=None):
        extra = {'scale': scale} if scale else {}
        c.call('map_scatter', map=M, op='scatter', set=set_id, points=[q], radius=r, density=density,
               seed=cr.randint(1, 10 ** 6), **extra)
    step = 5
    for gz in range(6, SIZE // step - 5):
        for gx in range(6, SIZE // step - 5):
            x, z = gx * step + cr.uniform(-2.5, 2.5), gz * step + cr.uniform(-2.5, 2.5)
            if ground.depth(x, z) > 0 or ground.wet(x, z):
                continue
            if ground.clear(x, z) > 5 or cr.random() < 0.2:
                continue
            if on_way(x, z, 7) or any(math.hypot(x - a, z - b) < 9 for a, b in PLACES):
                continue
            q = [x, z]
            pick = cr.random()
            if pick < 0.40:
                scatter('scatter.ancient-ferns', q, cr.uniform(4, 7), 0.6, [3.0, 5.5])
            elif pick < 0.52:
                scatter('scatter.ancient-flowers', q, cr.uniform(4, 6), 0.45, [4.0, 6.5])
            elif pick < 0.62:
                scatter('scatter.ancient-rubble', q, cr.uniform(3, 5), 0.5, [2.0, 3.5])
            elif pick < 0.74:
                for k in range(cr.randint(3, 7)):
                    a, d = cr.uniform(0, TAU), cr.uniform(0, 3.5)
                    put(cr.choice(['mushrooms-01-01', 'mushrooms-01-02', 'mushrooms-01-03', 'mushrooms-02-01',
                                   'mushrooms-02-02', 'mushrooms-03-01', 'mushrooms-03-02', 'mushrooms-03-03']),
                        x + d * math.cos(a), z + d * math.sin(a), scale=cr.uniform(4, 8))
            elif pick < 0.82:
                put(cr.choice(['treetrunk-01', 'treetrunk-02', 'treetrunk-03', 'treetrunk-04', 'treetrunk-05']),
                    x, z, scale=cr.uniform(3, 4.5))
                scatter('scatter.ancient-ferns', q, 5, 0.3)
            elif pick < 0.90:
                for k in range(cr.randint(2, 4)):
                    a, d = cr.uniform(0, TAU), cr.uniform(0, 3)
                    put(cr.choice(['glow-mushrooms', 'glow-mushrooms', 'glow-mushrooms-tall']),
                        x + d * math.cos(a), z + d * math.sin(a), scale=cr.uniform(7, 11))
            else:
                for k in range(cr.randint(2, 4)):
                    a, d = cr.uniform(0, TAU), cr.uniform(0, 4)
                    put(cr.choice(['stone-01', 'stone-02', 'stone-04', 'stone-06', 'stone-01-v13']),
                        x + d * math.cos(a), z + d * math.sin(a), scale=cr.uniform(2.2, 4.5))
                scatter('scatter.ancient-ferns', q, 5, 0.35)
            made += 1
    print(made, 'clumps')


def cliffs_and_banks(c):
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)
    seed = 100
    rim_outer = arc(*H, RIM_OUT, RIM_FROM - 4, RIM_TO + 2, 30)
    hollow_edge = arc(*H, HOLLOW_R, 0, 360, 36)
    rock_inner = arc(*H, HOLLOW_R + 1, ROCK_FROM + 4, ROCK_TO - 4, 24)
    for line, modes in ((rim_outer, ('foot', 'rim')), (hollow_edge, ('foot', 'rim')), (rock_inner, ('foot',))):
        for mode in modes:
            seed += 7
            call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=line, radius=8, density=0.5,
                 mode=mode, reach=4, seed=seed)
            if mode == 'foot':
                call('map_scatter', op='scatter', set='scatter.ancient-rubble', points=line, radius=8,
                     density=0.35, mode='foot', reach=5, seed=seed + 1)
                call('map_scatter', op='scatter', set='scatter.ancient-roots', points=line, radius=8,
                     density=0.12, mode='foot', reach=5, seed=seed + 2)
    for line in (STREAM, STREAM_UP):
        seed += 11
        call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=line, radius=18, density=0.7,
             mode='bank', reach=6, seed=seed)
        call('map_scatter', op='scatter', set='scatter.ancient-reeds', points=line, radius=14, density=0.85,
             mode='bank', reach=2, seed=seed + 1)
        call('map_scatter', op='scatter', set='scatter.ancient-rubble', points=line, radius=16, density=0.2,
             mode='bank', reach=3, seed=seed + 2)
        call('map_scatter', op='scatter', set='scatter.ancient-flowers', points=line, radius=16, density=0.15,
             mode='bank', reach=6, seed=seed + 3)


def paint_ground(c, ground):
    pr = random.Random(77)
    def dab(layer, points, r, s, falloff=0.9, grain=0.5):
        c.call('map_paint', map=M, layer=layer, points=[[round(x, 2), round(z, 2)] for x, z in points],
               radius=round(r, 2), strength=round(min(1.0, s), 3), falloff=falloff, noise=grain)
    step = 20
    for gz in range(-1, SIZE // step + 2):
        for gx in range(-1, SIZE // step + 2):
            x, z = gx * step + pr.uniform(-7, 7), gz * step + pr.uniform(-7, 7)
            if not (-14 < x < SIZE + 14 and -14 < z < SIZE + 14) or ground.wet(x, z):
                continue
            moss, earth, litter = noise(x, z, 1, 110), noise(x, z, 2, 70), noise(x, z, 3, 80)
            if ground.depth(x, z) >= 1:
                dab(LITTER, [(x, z)], pr.uniform(20, 30), 0.45 + 0.4 * litter, falloff=1.0, grain=0.2)
                if moss > 0.5:
                    dab(MOSS, [(x, z)], pr.uniform(16, 24), 0.45, falloff=1.0, grain=0.2)
                continue
            if ground.clear(x, z) < 10:
                dab(LITTER, [(x, z)], pr.uniform(12, 18), 0.25 + 0.4 * litter, falloff=1.0, grain=0.25)
            if moss > 0.5:
                dab(MOSS, [(x, z)], pr.uniform(16, 26), 0.3 + 1.4 * (moss - 0.5), falloff=1.0, grain=0.15)
    # The colony's road: worn earth, paved where it gathers (the waystation, the ford's banks).
    dab(EARTH, ROAD_LINE, 7, 0.45, falloff=1.0, grain=0.25)
    dab(EARTH, ROAD_LINE, 3.6, 0.85, falloff=0.7, grain=0.15)
    dab(EARTH, RIM_ROAD, 6, 0.35, falloff=1.0, grain=0.3)
    dab(EARTH, CLIMB, 6, 0.4, falloff=1.0, grain=0.25)
    dab(EARTH, CLIMB, 3.2, 0.7, falloff=0.7, grain=0.2)
    dab(PEBBLES, RIM_ROAD, 3.5, 0.5, falloff=0.8, grain=0.35)
    for line in PATH_LINES:
        dab(EARTH, line, 2.6, 0.5, falloff=0.9, grain=0.35)
    for at, r in ((START, 11), (FORD, 7), (RAMP_FOOT, 7)):
        dab(PAVING, [at], r, 0.8, falloff=0.6, grain=0.45)
    for line in (STREAM, STREAM_UP):
        dab(PEBBLES, line, 9, 0.5, falloff=1.0, grain=0.25)
    print('painted')


def grass(c):
    ground = Ground(PACKAGE)
    span = SIZE + 32
    raw = open(os.path.join(PACKAGE, 'terrain', 'paint.grid'), 'rb').read()
    paint = zlib.decompress(raw[16:])
    side = span * 2 + 1
    slices = len(paint) // (side * side)
    def painted(x, z):
        i, j = int(round(2 * (x + 16))), int(round(2 * (z + 16)))
        k = j * side + i
        weights = [paint[n * side * side + k] for n in range(slices)]
        return sum(weights) / 255.0, (weights[MOSS - 1] if MOSS <= slices else 0) / 255.0
    cells = bytearray(span * span)
    for gz in range(span):
        for gx in range(span):
            x, z = gx - 16 + 0.5, gz - 16 + 0.5
            if ground.depth(x, z) > 0 or ground.wet(x, z) or ground.wet(x + 1, z + 1):
                continue
            if near_line(x, z, [ROAD_LINE], 3.4) or near_line(x, z, PATH_LINES, 1.8):
                continue
            wobble = 2.5 * math.sin(x * 0.11 + 1.7) * math.cos(z * 0.09 + 0.4) + 1.5 * math.sin((x + z) * 0.23)
            share, moss = painted(x, z)
            dither = _hash(gx, gz, 9)
            if share > 0.45:
                if moss > 0.4 and dither < 0.35:
                    cells[gz * span + gx] = 3
                continue
            if share > 0.25 and dither < (share - 0.25) / 0.2:
                continue
            cells[gz * span + gx] = 2 if ground.clear(x, z) < 6 + wobble else 1
    import base64
    c.call('edit', label='The Hollow Brood: grass', commands=[
        {'op': 'grid', 'document': D.replace('map.json', 'terrain/grass-cover.grid'), 'element': 'u8',
         'width': span, 'height': span, 'bytes': base64.b64encode(bytes(cells)).decode()}])


def dress(c):
    c.call('save', force=True)
    ground = Ground(PACKAGE)
    c.call('edit', label='Clear the scenery', commands=[{'op': 'set', 'document': SC, 'pointer': '/objects',
                                                         'value': []}])
    dress_frame(c, ground)
    cliffs_and_banks(c)
    clumps(c, ground)
    paint_ground(c, ground)
    places(c, ground)
    trees(ground)
    objects = c.call('read_document', document=SC)['value']['objects']
    print(len(objects), 'scattered and patched,', len(SCENERY), 'placed')
    weather(objects + SCENERY)
    # The ford's banks open: no fallen trunks heaped by the crossing.
    objects = [o for o in objects if not ('treetrunk' in o['asset'] and math.hypot(o['x'] - FORD[0], o['z'] - FORD[1]) < 24)]
    SCENERY[:] = [o for o in SCENERY if not ('treetrunk' in o['asset'] and math.hypot(o['x'] - FORD[0], o['z'] - FORD[1]) < 24)]
    objects = camera_safe(objects, ground)
    SCENERY[:] = camera_safe(SCENERY, ground)
    c.call('edit', label='The Hollow Brood: places', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': objects + SCENERY}])
    c.call('save', force=True)
    grass(c)
    c.call('save', force=True)


# Metres of height per unit of scale (the ancient pack's trees as built).
TALL = {'tree-01': 8.7, 'tree-02': 11.7, 'tree-03': 15.0}
TAN = math.tan(math.radians(56))   # the game camera's pitch: it looks north, down at 56 degrees


def camera_safe(objects, ground):
    """The game camera looks north from the south: a tall tree hides the walkable ground
    north of it closer than its height over 1.48. Trees are cut down to what the ground
    north of them allows; those that would be bushes go."""
    kept, cut, gone = [], 0, 0
    for o in objects:
        name = o['asset'].rsplit('.', 1)[-1]
        per = TALL.get(name)
        if not per:
            kept.append(o)
            continue
        h = per * o['scale']
        base = ground.height(o['x'], o['z'])
        crown = 0.3 * h
        allowed = h
        for dd in range(0, int(h / TAN) + 2, 2):
            for dx in (-crown, 0, crown):
                x, z = o['x'] + dx, o['z'] - dd
                if not (0 <= x < SIZE and 0 <= z < SIZE):
                    continue
                if ground.depth(x, z) == 0 and not ground.wet(x, z):
                    allowed = min(allowed, ground.height(x, z) - base + TAN * max(dd - crown * 0.5, 0) - 3)
        if allowed >= h:
            kept.append(o)
        elif allowed / per >= 2.4:
            o['scale'] = round(allowed / per, 3)
            kept.append(o)
            cut += 1
        elif allowed > 6:
            o['asset'] = 'scenery.ancient.' + ['bush-01', 'bush-02', 'bush-03', 'bush-04'][int(o['x'] * 7 + o['z']) % 4]
            o['scale'] = round(min(3.4, allowed / 3.2), 3)
            kept.append(o)
            cut += 1
        else:
            gone += 1
    print('camera: cut', cut, 'removed', gone)
    return kept


def trees(ground):
    """Trees lean over the way from the forest's edge, giants stand deep in it."""
    tr = random.Random(29)
    spots = []
    for _ in range(60000):
        x, z = tr.uniform(-10, SIZE + 10), tr.uniform(-10, SIZE + 10)
        d = ground.depth(x, z)
        if d < 2.5 or ground.wet(x, z):
            continue
        if d < 9:
            gap = 9
        elif d > 6 and not (B - 4 < x < SIZE - B + 4 and B - 4 < z < SIZE - B + 4) and tr.random() < 0.3:
            gap = 30
        else:
            continue
        if all(math.hypot(x - a, z - b) > max(gap, g) for a, b, g in spots):
            spots.append((x, z, gap))
    for x, z, gap in spots:
        if gap == 30:
            put(tr.choice(['tree-02', 'tree-03']), x, z, scale=tr.uniform(7.5, 10.5))
        else:
            put(tr.choice(['tree-01', 'tree-01', 'tree-02', 'tree-03']), x, z, scale=tr.uniform(2.8, 4.4))
    print(len(spots), 'trees')


def scatter_at(c, set_id, at, r, density, seed, **kw):
    c.call('map_scatter', map=M, op='scatter', set=set_id, points=[list(at)], radius=r, density=density, seed=seed,
           **kw)


def around(at, r, k, n, jitter=0.0, rr=drng):
    a = k * TAU / n + rr.uniform(-jitter, jitter)
    return at[0] + r * math.cos(a), at[1] + r * math.sin(a)


def facing(frm, to):
    """The yaw that turns a piece's front (+z) from `frm` towards `to`."""
    return math.atan2(to[0] - frm[0], to[1] - frm[1])


GLOW = ['glow-mushrooms', 'glow-mushrooms', 'glow-mushrooms-tall']


EFFECTS = None


def effect(id_):
    """The effect if the content has it (the mission's own effects are made alongside the map)."""
    global EFFECTS
    if EFFECTS is None:
        import glob
        EFFECTS = set()
        for f in glob.glob(os.path.join(ROOT, 'base', 'effects', '**', '*.json'), recursive=True):
            try:
                EFFECTS.add(json.load(open(f)).get('id'))
            except (ValueError, AttributeError):
                pass
    return id_ if id_ in EFFECTS else None


def with_effect(extra, id_, **at):
    e = effect(id_)
    if e:
        extra.setdefault('effects', []).append(dict({'effect': e}, **at))
    return extra
SMALL_STONES = ['stone-03', 'stone-03-v11', 'stone-03-v16', 'stone-03-v20', 'stone-03-v5']
BIG_STONES = ['stone-01', 'stone-02', 'stone-04', 'stone-06', 'stone-02-v9', 'stone-01-v13']
WITHERED = ['scenery.hollow-withered-fern', 'scenery.hollow-withered-fern-tall', 'scenery.giants-withered']
SICKLY = '#c9b8e8'


def glow_cluster(at, n, r, rr, scale=(7, 11)):
    for k in range(n):
        a, d = rr.uniform(0, TAU), rr.uniform(0, r)
        put(rr.choice(GLOW), at[0] + d * math.cos(a), at[1] + d * math.sin(a), scale=rr.uniform(*scale))


def places(c, ground):
    """The set pieces, place by place, along the walk."""
    pr = random.Random(91)
    seed = 500

    # -- The waystation: the column's last paved stop, two old waystones either side of
    #    the road out, a fallen log for a bench, glowing caps along the pool's bank.
    out = smooth(ROAD)[4]
    side = (out[1] - START[1], -(out[0] - START[0]))
    n = math.hypot(*side)
    for s in (-1, 1):
        put('column-01', out[0] + s * 8 * side[0] / n, out[1] + s * 8 * side[1] / n, scale=3.0,
            yaw=pr.uniform(0, TAU))
    put('treetrunk-02', START[0] - 12, START[1] + 8, yaw=0.6, scale=3.2)
    put('column-base-01', START[0] - 14, START[1] - 9, scale=3.2)
    put('pot-01', START[0] - 11, START[1] - 12, scale=2.6)
    put('pot-02', START[0] - 16, START[1] - 5, scale=2.4)
    glow_cluster((LILY[0] - 12, LILY[1] - 8), 4, 3, pr)
    glow_cluster((START[0] + 6, START[1] + 16), 3, 3, pr)

    # -- The lily pool: pads and glowing pads on the slow water, reeds, the frog's pad.
    for k in range(16):
        a, d = pr.uniform(0, TAU), pr.uniform(2, 9)
        x, z = LILY[0] + d * math.cos(a), LILY[1] + d * math.sin(a)
        if ground.wet(x, z):
            put(pr.choice(['lily-pad-a', 'lily-pad-b', 'lily-pad-c', 'lily-pad-d']), x, z, scale=pr.uniform(1.6, 2.8),
                elevation=2.63, heightMode='absolute', tint='#6f9c94')
    for x, z in ((LILY[0] - 3, LILY[1] - 3), (LILY[0] + 4, LILY[1] + 5)):
        put('glow-lily-pads', x, z, scale=2.8, elevation=2.64, heightMode='absolute', tint='#a8e8dc')
    put('lake-wisps', LILY[0], LILY[1], elevation=2.7, heightMode='absolute')

    # -- The mushroom glade: a fairy ring of glowing caps round the caplings, a great red
    #    toadstool standing over it.
    ring_at = (MUSHROOMS[0] + 2, MUSHROOMS[1] + 2)
    put('scenery.glade-mushroom-ring', ring_at[0], ring_at[1], scale=2.2)
    for k in range(14):
        x, z = around(ring_at, 13, k, 14, 0.1, pr)
        if not on_way(x, z, 4):
            put(pr.choice(GLOW), x, z, scale=pr.uniform(6, 9))
    put('scenery.mega-mushroom', MUSHROOMS[0] - 16, MUSHROOMS[1] - 8, scale=1.1, yaw=0.4)
    put('scenery.mega-mushroom', MUSHROOMS[0] - 21, MUSHROOMS[1] + 2, scale=0.7, yaw=2.0)

    # -- The junction: an old waystone where the path to the webs leaves; no light down it.
    put('column-03-v0', JUNCTION[0] - 7, JUNCTION[1] - 9, scale=3.0, yaw=1.1)
    put('scenery.giants-feather', JUNCTION[0] - 22, JUNCTION[1] + 12, scale=0.9, yaw=2.2)

    # -- The old webs: silk over everything, the patrol's cocoons, dead things, no glow.
    for k in range(6):
        x, z = around(WEBS, pr.uniform(8, 15), k, 6, 0.4, pr)
        put(pr.choice(['scenery.hollow-web-drape', 'scenery.hollow-web-sheet', 'scenery.hollow-web-tangle']), x, z,
            scale=pr.uniform(1.0, 1.4), yaw=facing((x, z), WEBS))
    for (dx, dz), kind in (((4, -6), 'standing'), ((-8, 4), 'lying'), ((10, 5), 'hanging'), ((-3, 10), 'standing')):
        put(f'scenery.hollow-cocoon-{kind}', WEBS[0] + dx, WEBS[1] + dz, scale=1.0)
    for k in range(10):
        a, d = pr.uniform(0, TAU), pr.uniform(10, 17)
        put(pr.choice(WITHERED), WEBS[0] + d * math.cos(a), WEBS[1] + d * math.sin(a), scale=pr.uniform(0.8, 1.3))
    put('scenery.hollow-ant-husk', WEBS[0] - 5, WEBS[1] - 9, scale=1.0, yaw=0.8)
    # Silk strung along the way in, pale caps glowing cold where the webs begin.
    for k, (x, z) in enumerate(smooth(PATHS[0], 4)[3:]):
        if k % 3 == 0:
            for s_ in (-1, 1):
                if pr.random() < 0.6:
                    put(pr.choice(['scenery.hollow-web-drape', 'scenery.hollow-web-tangle']), x + s_ * 6, z + pr.uniform(-2, 2),
                        scale=pr.uniform(0.7, 1.0), yaw=pr.uniform(0, TAU))
    for at in ((WEBS[0] + 14, WEBS[1] - 8), (WEBS[0] - 12, WEBS[1] + 10), (WEBS[0] + 2, WEBS[1] + 16)):
        for k in range(3):
            a, d = pr.uniform(0, TAU), pr.uniform(0, 2.5)
            put('glow-mushrooms', at[0] + d * math.cos(a), at[1] + d * math.sin(a), scale=pr.uniform(6, 9),
                tint='#c8d4ff')

    # -- The burrow: an old mound fallen in, a flask's cache in its mouth.
    put('scenery.hollow-collapsed-mound', BURROW[0] - 7, BURROW[1] - 9, scale=0.7, yaw=0.3)
    put('scenery.giants-snail-shell', BURROW[0] + 12, BURROW[1] - 4, scale=0.9, yaw=2.6)

    # -- The ford: stepping stones across, waystones on both banks.
    across = (FORD[0] - 142, FORD[1] - 199)
    for k in range(-5, 6):
        t = k / 5
        x, z = FORD[0] + 13 * t * 0.93 + pr.uniform(-0.4, 0.4), FORD[1] + 13 * t * 0.36 + pr.uniform(-1.0, 1.0)
        put(pr.choice(SMALL_STONES), x, z, scale=pr.uniform(2.2, 3.0))
    for bank in (-1, 1):
        for dz in (-8, 8):
            put(pr.choice(['column-01', 'column-02', 'column-03-v0']), FORD[0] + bank * 17, FORD[1] + dz - bank * 3,
                scale=3.2)

    # -- The sap spring: a rest under a fallen oak leaf, flowers glowing round it.
    put('scenery.giants-leaf-oak', SPRING[0] - 14, SPRING[1] + 12, scale=0.9, yaw=2.3)
    put('glow-flowers', SPRING[0] - 6, SPRING[1] + 5, scale=4.2)
    put('glow-flowers', SPRING[0] + 4, SPRING[1] - 7, scale=3.8)
    for k in range(6):
        a, d = pr.uniform(0, TAU), pr.uniform(5, 9)
        put(pr.choice(['flower-06-01', 'flower-06-02', 'flower-02', 'flower-05']), SPRING[0] + d * math.cos(a),
            SPRING[1] + d * math.sin(a), scale=pr.uniform(3.5, 5))

    # -- The beetle wreck: a great husk on its back, bark slabs round it.
    put('scenery.giants-beetle-husk', WRECK[0] + 6, WRECK[1] + 4, scale=1.1, yaw=1.9)
    put('scenery.giants-bark-slab', WRECK[0] - 8, WRECK[1] + 7, scale=0.9, yaw=0.7)
    for at in ((WRECK[0] - 12, WRECK[1] - 8), (WRECK[0] + 14, WRECK[1] - 6), (WRECK[0] + 2, WRECK[1] + 14)):
        glow_cluster(at, 3, 2.5, pr, (7, 10))
    for k in range(5):
        a, d = pr.uniform(0, TAU), pr.uniform(8, 14)
        put(pr.choice(['scenery.giants-acorn-cup', 'scenery.giants-twig', 'stone-03']),
            WRECK[0] + d * math.cos(a), WRECK[1] + d * math.sin(a), scale=pr.uniform(0.5, 0.8), yaw=pr.uniform(0, TAU))

    # -- The falls and the sick pool: the Hollow's water drops out of the cleft too bright;
    #    round the pool the plants have withered, the caps bleached, ants lie dead.
    for k in range(5):
        x, z = around(SICK, pr.uniform(11, 15), k, 5, 0.3, pr)
        if not ground.wet(x, z) and not on_way(x, z, 4):
            put(pr.choice(['scenery.substance-pool', 'scenery.substance-pool-small']), x, z, scale=pr.uniform(1.0, 1.4))
    for k in range(16):
        a, d = pr.uniform(0, TAU), pr.uniform(12, 22)
        x, z = SICK[0] + d * math.cos(a), SICK[1] + d * math.sin(a)
        if not ground.wet(x, z) and not on_way(x, z, 4):
            put(pr.choice(WITHERED + ['scenery.hollow-bleached-mushrooms', 'scenery.hollow-toppled-mushrooms']), x, z,
                scale=pr.uniform(0.8, 1.2))
    put('scenery.hollow-ant-corpse', SICK[0] + 8, SICK[1] + 12, scale=1.0, yaw=2.0)
    put('scenery.hollow-ant-husk', SICK[0] - 2, SICK[1] + 16, scale=1.0, yaw=0.4)

    # -- The Moonlit Hollow: the broodkeepers' shrine on the ledge over the falls, its
    #    lantern still burning; moonlight, glowing flowers; ferns hide the neck.
    put('scenery.hollow-broodkeepers-shrine', SECRET[0] + 1, SECRET[1] - 3, scale=1.0, yaw=facing(SECRET, H))
    beam = (SECRET[0] + 1 + 3.5 * (H[0] - SECRET[0]) / math.hypot(H[0] - SECRET[0], H[1] - SECRET[1]),
            SECRET[1] - 3 + 3.5 * (H[1] - SECRET[1]) / math.hypot(H[0] - SECRET[0], H[1] - SECRET[1]))
    put('glow-flowers', beam[0], beam[1], scale=2.6, **with_effect({}, 'effect.environment.moonbeam'))
    put('glow-flowers', SECRET[0] + 4, SECRET[1] + 3, scale=4.0)
    put('glow-flowers', SECRET[0] - 5, SECRET[1] + 4, scale=3.6)
    put('lake-wisps', SECRET[0], SECRET[1], elevation=15.4, heightMode='absolute')
    put('glow-mushrooms-tall', SECRET[0] + 6, SECRET[1] - 4, scale=9)
    for k in range(6):
        x, z = polar(*H, 55 + k * 3, -42 + pr.uniform(-1.5, 1.5))
        put(pr.choice(['plant-03-01', 'plant-03-02', 'plant-05', 'plant-06']), x, z, scale=pr.uniform(3.6, 4.6))

    # -- The hornets' ledge: their paper nest hung over the drop.
    put('scenery.giants-hornet-nest', HORNETS[0] + 4, HORNETS[1] + 5, scale=0.8, yaw=0.5)

    # -- The survivors' chamber: an old mound behind the fallen tunnel mouth.
    mound = polar(*H, 106, CHAMBER_A)
    put('scenery.hollow-collapsed-mound', mound[0], mound[1], scale=0.6, yaw=2.4)

    # -- The rim: the dead the picket left, bleached caps along the lip looking down.
    for k in range(10):
        x, z = polar(*H, RIM_IN + 4 + pr.uniform(0, 3), 120 - k * 16)
        put(pr.choice(['scenery.hollow-bleached-mushrooms', 'scenery.hollow-withered-fern']), x, z,
            scale=pr.uniform(0.8, 1.2))
    for at in (polar(*H, 57, 30), polar(*H, 60, 22)):
        put(pr.choice(['scenery.hollow-ant-corpse', 'scenery.hollow-ant-husk']), at[0], at[1], scale=1.0)

    # -- The Hollow: the nest, pale and still lit, glowing pools round the deep one, the
    #    brood's cocoons, bleached caps and silk.
    nest = NEST
    put('scenery.hollow-nest', nest[0], nest[1], scale=1.7, yaw=facing(nest, POOL), tint='#d9cfe6')
    mouth = (nest[0] + 2, nest[1] + 12)
    put('scenery.hollow-bleached-mushrooms', mouth[0], mouth[1], scale=0.7,
        **with_effect({}, 'effect.environment.hollow-breath'))
    for k in range(7):
        x, z = around(POOL, pr.uniform(18, 26), k, 7, 0.3, pr)
        if not ground.wet(x, z):
            put(pr.choice(['scenery.substance-pool', 'scenery.substance-pool-small', 'scenery.substance-pool-large']), x,
                z, scale=pr.uniform(1.0, 1.5))
    for k in range(22):
        a, d = pr.uniform(0, TAU), pr.uniform(14, HOLLOW_R - 6)
        x, z = H[0] + d * math.cos(a), H[1] + 0.9 * d * math.sin(a)
        if not ground.wet(x, z) and math.hypot(x - nest[0], z - nest[1]) > 14:
            put(pr.choice(['scenery.hollow-bleached-mushrooms', 'scenery.hollow-toppled-mushrooms',
                           'scenery.hollow-cocoon-lying', 'scenery.hollow-cocoon-standing'] + WITHERED), x, z,
                scale=pr.uniform(0.8, 1.3))
    for k in range(4):
        x, z = polar(*H, HOLLOW_R - 3, 200 + k * 30)
        put('scenery.hollow-web-drape', x, z, scale=1.3, yaw=facing((x, z), H))
    # The deep pool and the sick pool lit from below: pale pads glowing violet on the water.
    for at, surface, n, r in ((POOL, 8.7, 6, 9), (SICK, SURFACE, 4, 7)):
        put('glow-lily-pads', at[0], at[1], scale=2.6, elevation=surface + 0.04, heightMode='absolute', tint='#c9a8ff',
            **with_effect({'light': {'color': '#8a5cff', 'intensity': 2.0, 'range': 12}}, 'effect.environment.sick-pool'))
        for k in range(n):
            a, d = pr.uniform(0, TAU), pr.uniform(0, r)
            x, z = at[0] + d * math.cos(a), at[1] + 0.8 * d * math.sin(a)
            if ground.wet(x, z):
                put('glow-lily-pads', x, z, scale=pr.uniform(2.0, 3.0), elevation=surface + 0.04, heightMode='absolute',
                    tint='#c9a8ff', light={'color': '#8a5cff', 'intensity': 1.6, 'range': 9})
    # -- The falls: a sheet of water over the cleft's lip into the sick pool.
    lipx = polar(*H, 49, CLEFT)
    put('scenery.glade-waterfall', lipx[0], lipx[1], yaw=facing(H, lipx), scale=0.42, elevation=2.4,
        heightMode='absolute', tint='#b9a6ff')
    foot = polar(*H, 55, CLEFT)
    put('glow-lily-pads', foot[0], foot[1], scale=1.6, elevation=SURFACE + 0.04, heightMode='absolute', tint='#c9a8ff',
        **with_effect({}, 'effect.environment.falls-mist'))

    # -- The rim's outer half: a hedge of ferns and bushes, old trees behind, so the way runs
    #    along the lip; open where the ledges and the chamber leave it.
    for k in range(70):
        a = RAMP - 10 - k * (RAMP - 10 + 44) / 70
        if any(abs(a - b) < 9 for b in (62, CHAMBER_A)):
            continue
        r = pr.uniform(64, 72)
        x, z = polar(*H, r, a + pr.uniform(-1, 1))
        if ground.depth(x, z) == 0:
            put(pr.choice(['plant-03-01', 'plant-03-02', 'plant-05', 'plant-06', 'bush-01', 'bush-03', 'bush-04']), x, z,
                scale=pr.uniform(2.6, 4.2))
        if k % 3 == 0:
            x, z = polar(*H, 71 + pr.uniform(0, 2), a)
            if ground.depth(x, z) == 0:
                put(pr.choice(['tree-01', 'tree-02']), x, z, scale=pr.uniform(1.8, 2.8))

    # -- The rim's walk: ferns, stones and pale caps either side of the way, thinning
    #    towards the Hollow's lip; nothing on the way itself.
    for k in range(110):
        a = RAMP - 12 - k * (RAMP - 12 + 40) / 110 + pr.uniform(-1, 1)
        r = pr.choice([pr.uniform(49, 53), pr.uniform(61, 64)])
        x, z = polar(*H, r, a)
        if on_way(x, z, 3.5) or any(math.hypot(x - p[0], z - p[1]) < 10 for p in (HORNETS, CHAMBER)):
            continue
        roll = pr.random()
        if roll < 0.35:
            put(pr.choice(['plant-01-01', 'plant-02-01', 'plant-04-02', 'plant-09-01', 'plant-12-01']), x, z,
                scale=pr.uniform(2.4, 3.8))
        elif roll < 0.55:
            put(pr.choice(SMALL_STONES), x, z, scale=pr.uniform(1.2, 2.2))
        elif roll < 0.75 and r < 55:
            put('scenery.hollow-bleached-mushrooms', x, z, scale=pr.uniform(0.6, 0.9))
        elif roll < 0.85:
            put(pr.choice(['flower-06-01', 'flower-06-02', 'flower-02']), x, z, scale=pr.uniform(3.2, 4.5))

    # -- The Hollow's gate at the foot of the climb: dead watchers' things, bleached caps.
    for k in range(9):
        a, d = pr.uniform(0, TAU), pr.uniform(9, 16)
        x, z = RAMP_FOOT[0] + d * math.cos(a), RAMP_FOOT[1] + d * math.sin(a)
        if ground.depth(x, z) == 0 and not ground.wet(x, z) and not on_way(x, z, 5):
            piece = pr.choice(['scenery.hollow-bleached-mushrooms', 'scenery.hollow-withered-fern', 'stone-02', 'stone-04'])
            put(piece, x, z, scale=pr.uniform(0.8, 1.2) if 'hollow' in piece else pr.uniform(1.6, 2.6))
    stream_banks(ground)
    road_furniture(c, ground)


def stream_banks(ground):
    """The stream's banks dense: stones half in the water, reeds and ferns, glowing caps,
    lily pads in rafts on the slow water; the ford and the pools left to their own pieces."""
    br = random.Random(71)
    pads = ['lily-pad-a', 'lily-pad-b', 'lily-pad-c', 'lily-pad-d']
    ferns = ['plant-01-01', 'plant-01-02', 'plant-02-01', 'plant-04-01', 'plant-04-02', 'plant-09-01', 'plant-12-01']
    line = smooth(STREAM[1:], 5)
    widths = STREAM_WIDTHS[1:]
    n = len(line)
    for k in range(1, n - 1):
        (ax, az), (bx, bz) = line[k - 1], line[k + 1]
        d = math.hypot(bx - ax, bz - az) or 1
        nx, nz = -(bz - az) / d, (bx - ax) / d
        seg = min(k / 5, len(widths) - 1.001)
        w = widths[int(seg)] + (widths[min(int(seg) + 1, len(widths) - 1)] - widths[int(seg)]) * (seg - int(seg))
        x0, z0 = line[k]
        if math.hypot(x0 - FORD[0], z0 - FORD[1]) < 16 or z0 > SIZE - B + 6:
            continue
        for side in (-1, 1):
            if br.random() < 0.15:
                continue
            ex, ez = x0 + side * nx * w / 2, z0 + side * nz * w / 2
            if on_way(ex, ez, 6):
                continue
            roll = br.random()
            if roll < 0.4:
                o = br.uniform(-1.5, 1.0)
                put(br.choice(BIG_STONES), ex + side * nx * o, ez + side * nz * o, scale=br.uniform(0.9, 1.8),
                    pitch=round(br.uniform(-0.2, 0.2), 3))
            if br.random() < 0.55:
                o = br.uniform(-2.5, 1.5)
                put(br.choice(SMALL_STONES), ex + side * nx * o + br.uniform(-1, 1), ez + side * nz * o,
                    scale=br.uniform(0.8, 1.5))
            if br.random() < 0.6:
                o = br.uniform(1.0, 4.0)
                put(br.choice(ferns), ex + side * nx * o, ez + side * nz * o, scale=br.uniform(2.6, 4.2))
            if br.random() < 0.18:
                o = br.uniform(1.5, 4.0)
                glow_cluster((ex + side * nx * o, ez + side * nz * o), br.randint(2, 3), 1.5, br, (6, 9))
            if br.random() < 0.28:
                o = br.uniform(1.5, w / 2 - 0.5)
                px, pz = ex - side * nx * o, ez - side * nz * o
                for j in range(br.randint(2, 5)):
                    put(br.choice(pads), px + br.uniform(-2, 2), pz + br.uniform(-2, 2), scale=br.uniform(1.4, 2.6),
                        elevation=SURFACE + 0.03, heightMode='absolute', tint='#6f9c94')
                if br.random() < 0.3:
                    put('glow-lily-pads', px, pz, scale=br.uniform(2.2, 3.0), elevation=SURFACE + 0.04,
                        heightMode='absolute', tint='#a8e8dc')


ROAD_KIT = os.path.join(ROOT, 'base', 'scenery', 'road')


def road_furniture(c, ground):
    """The colony's lantern road: railings along the water and the drops, lanterns either
    side every so often. Whole and burning to the ford; past it the Hollow's watch-lights
    gutter; at the Hollow's gate and on the rim they are out, the railings broken."""
    if not os.path.exists(os.path.join(ROAD_KIT, 'lantern-post.json')):
        print('no road kit yet')
        return
    fr = random.Random(43)
    clearings = [(START, 14), (MUSHROOMS, 15), (FORD, 22), (SPRING, 11), (SICK, 20), (FALLS, 18), (RAMP_FOOT, 12),
                 (JUNCTION, 16)]

    def walk(line, step):
        """Points every `step` metres along a line, with the unit tangent and normal there."""
        out, carry = [], 0.0
        for (ax, az), (bx, bz) in zip(line, line[1:]):
            d = math.hypot(bx - ax, bz - az)
            if d == 0:
                continue
            tx, tz = (bx - ax) / d, (bz - az) / d
            s = carry
            while s < d:
                out.append((ax + tx * s, az + tz * s, tx, tz, -tz, tx))
                s += step
            carry = s - d
        return out

    def in_clearing(x, z, extra=0):
        return any(math.hypot(x - a, z - b) < r + extra for (a, b), r in clearings)

    def standable(x, z):
        return ground.depth(x, z) == 0 and not ground.wet(x, z) and ground.clear(x, z) >= 1

    def lantern(x, z, nx, nz, s, state):
        yaw = math.atan2(-s * nz, s * nx)
        extra = {}
        asset = {'lit': 'lantern-post', 'gutter': 'lantern-post-dim'}.get(state, 'lantern-post-dark')
        if state in ('out', 'fallen'):
            extra['tint'] = '#8d8a96'
        if state == 'fallen':
            extra['pitch'] = round(fr.choice([-1, 1]) * fr.uniform(1.25, 1.45), 3)
            extra['elevation'] = -0.3
        elif state == 'lit':
            with_effect(extra, 'effect.environment.lantern-motes', x=-0.47, y=3.25, z=0)
        elif state == 'out' and fr.random() < 0.5:
            with_effect(extra, 'effect.environment.dead-lantern-wisp', x=-0.47, y=3.25, z=0)
        put('scenery.road.' + asset, x, z, yaw=round(yaw + fr.uniform(-0.15, 0.15), 3), scale=fr.uniform(0.95, 1.1),
            **extra)

    def railing(x, z, tx, tz, broken=0.0):
        yaw = math.atan2(tx, tz)
        if broken and fr.random() < broken:
            if fr.random() < 0.5:
                return
            put('scenery.road.railing', x, z, yaw=round(yaw + fr.uniform(-0.5, 0.5), 3), scale=1.0,
                pitch=round(fr.uniform(-0.5, 0.5), 3), roll=round(fr.uniform(0.6, 1.2), 3), elevation=-0.4,
                tint='#8a8790')
            return
        put('scenery.road.railing', x, z, yaw=round(yaw, 3), scale=1.0)

    road = smooth(ROAD, 10)
    total = sum(math.hypot(b[0] - a[0], b[1] - a[1]) for a, b in zip(road, road[1:]))
    # How far along the road the ford lies: lanterns burn before it, gutter after.
    ford_at = min(range(len(road)), key=lambda k: math.hypot(road[k][0] - FORD[0], road[k][1] - FORD[1]))
    ford_s = sum(math.hypot(b[0] - a[0], b[1] - a[1]) for a, b in zip(road[:ford_at], road[1:ford_at + 1]))

    # Railings: segments of 5.25 m either side, posts at the joints, gaps where the
    # road opens into a clearing and now and then on its own.
    s = 0.0
    for x, z, tx, tz, nx, nz in walk(road, 5.25):
        s += 5.25
        for side in (-1, 1):
            px, pz = x + side * 6.0 * nx, z + side * 6.0 * nz
            if in_clearing(px, pz, 2) or not standable(px, pz) or not standable(px + tx * 3, pz + tz * 3) \
                    or not standable(px - tx * 3, pz - tz * 3) or near_line(px, pz, PATH_LINES, 8):
                continue
            # the water side always; the other side two runs in three
            water = any(ground.wet(px + side * nx * k, pz + side * nz * k) for k in (4, 8, 12, 16))
            if not water and (int(s / 21) + side) % 3 == 0:
                continue
            railing(px + tx * 2.62, pz + tz * 2.62, tx, tz, broken=0.0 if s < ford_s else 0.18)
            put('scenery.road.railing-post', px, pz, scale=fr.uniform(0.95, 1.15))
    # Lanterns every 17 m, alternating sides.
    side = 1
    s = 0.0
    for x, z, tx, tz, nx, nz in walk(road, 17):
        s += 17
        side = -side
        px, pz = x + side * 7.2 * nx, z + side * 7.2 * nz
        if not standable(px, pz) or any(math.hypot(px - a, pz - b) < r - 4 for (a, b), r in clearings[1:]):
            px, pz = x - side * 7.2 * nx, z - side * 7.2 * nz
            if not standable(px, pz):
                continue
        state = 'lit' if s < ford_s + 8 else ('gutter' if fr.random() < 0.7 else 'out')
        lantern(px, pz, nx, nz, side, state)
    # Waystation lanterns round the start, and both ends of the ford.
    for k in range(4):
        x, z = around(START, 15, k + 0.5, 4, 0.2, fr)
        if standable(x, z):
            lantern(x, z, START[0] - x, START[1] - z, -1, 'lit')

    # The ford: the footbridge over the shallows, lanterns at both ends.
    k = ford_at
    a, b = road[max(k - 3, 0)], road[min(k + 3, len(road) - 1)]
    tx, tz = b[0] - a[0], b[1] - a[1]
    d = math.hypot(tx, tz)
    tx, tz = tx / d, tz / d
    # (The footbridge's deck does not yet join the banks for the pathfinder: the ford stays a ford.)
    for end in (-1, 1):
        for side in (-1, 1):
            x, z = FORD[0] + end * 9.0 * tx + side * 4.5 * -tz, FORD[1] + end * 9.0 * tz + side * 4.5 * tx
            if standable(x, z):
                lantern(x, z, -tz, tx, side, 'lit')

    # The arches: the colony's at the waystation, lit; the Hollow's at the foot of the climb,
    # its watch-lights dark.
    for at, k, lit in ((START, 6, True), (RAMP_FOOT, len(road) - 6, False)):
        a, b = road[max(k - 2, 0)], road[min(k + 2, len(road) - 1)]
        yaw = math.atan2(b[0] - a[0], b[1] - a[1]) + math.pi / 2
        put('scenery.road.arch' + ('' if lit else '-dark'), road[k][0], road[k][1], yaw=round(yaw, 3), scale=1.1)

    # The climb: the Hollow's own lanterns, out or guttering, a broken railing on the drop.
    side = 1
    for x, z, tx, tz, nx, nz in walk(smooth(CLIMB, 6), 13):
        side = -side
        px, pz = x + side * 9.0 * nx, z + side * 9.0 * nz
        if standable(px, pz):
            lantern(px, pz, nx, nz, side, 'gutter' if fr.random() < 0.35 else 'out')
    for x, z, tx, tz, nx, nz in walk(smooth(CLIMB[:3], 6), 5.25):
        for s_ in (-1, 1):
            px, pz = x + s_ * 8.0 * nx, z + s_ * 8.0 * nz
            if standable(px, pz) and standable(px + tx * 5, pz + tz * 5) and not in_clearing(px, pz, -4):
                railing(px + tx * 2.62, pz + tz * 2.62, tx, tz, broken=0.4)
                put('scenery.road.railing-post', px, pz, scale=fr.uniform(0.95, 1.15))

    # The rim: the Hollow's own railing along the lip, broken; its lanterns out, some down.
    for x, z, tx, tz, nx, nz in walk(lip(HOLLOW_R + 3.5, RAMP - 8, -24, 48), 5.25):
        if standable(x, z) and standable(x + tx * 5, z + tz * 5):
            railing(x + tx * 2.62, z + tz * 2.62, tx, tz, broken=0.35)
            put('scenery.road.railing-post', x, z, scale=fr.uniform(0.95, 1.15))
    for k, (x, z, tx, tz, nx, nz) in enumerate(walk(lip(HOLLOW_R + 8, RAMP - 10, -20, 48), 19)):
        if standable(x, z):
            lantern(x, z, H[0] - x, H[1] - z, -1, 'fallen' if fr.random() < 0.4 else 'out')
    print('road furniture laid')


# ---------------------------------------------------------------------------------------
# The mission: units, camps, the mission section and the script's points.

MISSION = os.path.join(PACKAGE, 'mission.lua')


def snap(ground, p, need=2.5):
    """The nearest walkable point to p with `need` cells clear round it."""
    for r in range(0, 30):
        for k in range(max(1, r * 6)):
            a = k * TAU / max(1, r * 6)
            x, z = p[0] + r * 0.5 * math.cos(a), p[1] + r * 0.5 * math.sin(a)
            if ground.depth(x, z) == 0 and not ground.wet(x, z) and ground.clear(x, z) >= need:
                return [round(x), round(z)]
    raise SystemExit(f'nowhere to stand near {p}')


def along(line, d):
    """The point d metres along a line, and the unit direction there."""
    for (ax, az), (bx, bz) in zip(line, line[1:]):
        l = math.hypot(bx - ax, bz - az)
        if d <= l and l > 0:
            return [ax + (bx - ax) * d / l, az + (bz - az) * d / l], ((bx - ax) / l, (bz - az) / l)
        d -= l
    (ax, az), (bx, bz) = line[-2], line[-1]
    l = math.hypot(bx - ax, bz - az)
    return [bx, bz], ((bx - ax) / l, (bz - az) / l)


def cam(id_, focus, eye_at, distance, pitch, height=1.0, fov=36.0, roll=None):
    """A saved camera looking at `focus` from the side `eye_at` lies on."""
    yaw = math.degrees(math.atan2(eye_at[0] - focus[0], eye_at[1] - focus[1])) % 360
    c = {'id': id_, 'x': round(focus[0], 1), 'y': round(focus[1], 1), 'height': height, 'distance': distance,
         'pitch': pitch, 'yaw': round(yaw, 1), 'fov': fov}
    if roll is not None:
        c['roll'] = roll
    return c


def mission_section(c):
    ground = Ground(PACKAGE)
    road = smooth(ROAD, 10)
    s = lambda p, need=2.5: snap(ground, p, need)
    P = {}   # the script's points

    # The column on the road out of the waystation; Tiv runs down it to meet them.
    walk1, d1 = along(road, 22)
    walk2, d2 = along(road, 40)
    P.update(walk1=s(walk1), walk2=s(walk2), tiv_meet=s(along(road, 29)[0]), tiv_lead=s(along(road, 52)[0]))
    tiv_start = s(along(road, 56)[0])
    behind = lambda p, k: [p[0] - d1[0] * k, p[1] - d1[1] * k]
    start = s(behind(walk1, 14))
    # The dead sentry: past the ford on the east bank; it staggers out of the ferns.
    sentry_q, _ = along(road, road_s(road, FORD) + 16)
    P['sentry_q'] = s(sentry_q)
    P['sentry_t'] = s([P['sentry_q'][0] + 6, P['sentry_q'][1] - 5])
    sentry_from = s([P['sentry_q'][0] + 14, P['sentry_q'][1] + 6], 1.5)
    P['sentry_fall'] = s([P['sentry_q'][0] + 6, P['sentry_q'][1] + 3])
    # The webs: the patrol held in silk at the back of the hollow.
    kesh = s([WEBS[0] - 4, WEBS[1] - 4])
    P.update(webs_q=s([WEBS[0] + 12, WEBS[1] + 4]), webs_t=s([WEBS[0] + 4, WEBS[1] + 3]), kesh=kesh)
    # The rim: where the Hollow opens below; Tiv hears the digging east.
    rim = polar(*H, 56, 32)
    P.update(rim_q=s(rim), rim_t=s(polar(*H, 60, 38)), hollow_c=[H[0], H[1]], chamber=[round(v) for v in CHAMBER])
    # The chamber: the survivors behind the rubble.
    neck_in = polar(*H, 84, CHAMBER_A)
    P.update(nurse=s(polar(*H, 86, CHAMBER_A), 1.5), q_chamber=s(polar(*H, 74, CHAMBER_A), 1.5),
             s1=s(polar(*H, 89, CHAMBER_A - 4), 1.2), s2=s(polar(*H, 89, CHAMBER_A + 4), 1.2),
             s3=s(polar(*H, 92, CHAMBER_A - 1), 1.2), nurse_out=s(polar(*H, 93, CHAMBER_A - 5), 1.2))
    # The Hollow: Ashka comes up out of the deep pool to meet them.
    P['ashka_meet'] = s([POOL[0] + 22, POOL[1] - 6])
    P['frog_hop'] = s([LILY[0] - 16, LILY[1] + 2], 1.5)
    P['pool'] = [POOL[0], POOL[1]]
    P['open_reset'] = [round(v) for v in walk2]

    hero_start = start
    column = [('queen', 'unit.ants.queen', hero_start)]
    for k, (name, definition) in enumerate([('raider.1', 'warrior'), ('raider.2', 'warrior'), ('raider.3', 'warrior'),
                                            ('raider.4', 'warrior'), ('needler.1', 'archer'), ('needler.2', 'archer')]):
        row, col = divmod(k, 2)
        p = behind(hero_start, 4 + 4 * row)
        p = [p[0] + (col * 2 - 1) * 3 * -d1[1], p[1] + (col * 2 - 1) * 3 * d1[0]]
        column.append((name, 'unit.ants.' + definition, s(p, 1.5)))
    column.append(('tiv', 'unit.ants.warrior', tiv_start))

    E = []
    def unit(id_, definition, at, owner='player.1', rot=None, **extra):
        e = {'id': id_, 'definition': definition, 'owner': owner, 'position': {'x': at[0], 'y': at[1]},
             'rotation': round(rot if rot is not None else drng.uniform(0, 360))}
        e.update(extra)
        E.append(e)
    heading = math.degrees(math.atan2(d1[0], d1[1]))
    for id_, definition, at in column:
        unit(id_, definition, at, rot=heading if id_ != 'tiv' else heading + 180)
    feral = {'appearance': {'scale': 1.12}}

    def cache(id_, at, item, kind='building.neutral.amber-cache'):
        unit(id_, kind, lattice(at), owner='none', rot=0,
             initialState={'inventory': {item: 1}})

    side = lambda d, off: (lambda p, v: [p[0] - v[1] * off, p[1] + v[0] * off])(*along(road, d))
    caches = [s(side(32, 9)), s(side(47, -9))]
    cache('cache.salve', caches[0], 'item.resin-salve')
    cache('cache.dew', caches[1], 'item.moon-dew')
    camps = []

    def camp(id_, members, home, aggro=5, leash=11, aggression='players', **extra):
        c = {'id': id_, 'members': members, 'home': {'x': home[0], 'y': home[1]}, 'aggroRange': aggro, 'leash': leash,
             'aggression': aggression}
        c.update(extra)
        camps.append(c)

    m = s([MUSHROOMS[0] - 2, MUSHROOMS[1] + 1])
    unit('mushrooms.0', 'unit.neutral.capling', s([m[0] - 4, m[1]]), owner='none')
    unit('mushrooms.1', 'unit.neutral.capling', s([m[0] + 4, m[1] + 2]), owner='none')
    camp('mushrooms', ['mushrooms.0', 'mushrooms.1'], m, lootPool='loot.camp.easy')
    unit('sentry', 'unit.ants.warrior', sentry_from, owner='player.3', activation='script', appearance={'scale': 1.15})
    w = s(WEBS)
    unit('webs.0', 'unit.neutral.webling', s([w[0] + 6, w[1] + 2]), owner='none')
    unit('webs.1', 'unit.neutral.webling', s([w[0] - 2, w[1] + 6]), owner='none')
    unit('webs.spitter.0', 'unit.neutral.spitter', s([w[0] - 6, w[1] - 1]), owner='none')
    camp('webs', ['webs.0', 'webs.1', 'webs.spitter.0'], w, aggro=6, leash=12, fixedDrops=['item.resin-salve'])
    unit('patrol.kesh', 'unit.ants.warrior', kesh, owner='player.4', activation='script')
    unit('patrol.2', 'unit.ants.warrior', s([kesh[0] - 5, kesh[1] + 4], 1.5), owner='player.4', activation='script')
    unit('whistle', 'item.scout-whistle', s([kesh[0] + 2, kesh[1] + 3], 1.0), owner='none', activation='script')
    b = s(BURROW)
    unit('burrow.0', 'unit.neutral.spitter', s([b[0] + 3, b[1] + 3]), owner='none')
    cache('cache.burrow', s([b[0] - 2, b[1] - 3]), 'item.trailkeeper-flask')
    camp('burrow', ['burrow.0'], b, aggro=4, leash=8)
    # The sick pool: the Hollow's ants drinking on its south bank.
    bank = s([168, 172], 3.5)
    for k, (dx, dz, kind) in enumerate(((-5, 0, 'warrior'), (3, -2, 'warrior'), (-1, 5, 'warrior'), (6, 4, 'burster'))):
        unit(f'feral.sick.{k + 1}' if kind == 'warrior' else 'feral.sick.burster', 'unit.ants.' + kind,
             s([bank[0] + dx, bank[1] + dz], 1.5), owner='player.8', rot=0, **feral)
    unit('spring', 'building.neutral.sap-spring', lattice(SPRING),
         owner='none', rot=0)
    wr = s(WRECK)
    unit('husk.0', 'unit.neutral.webling', s([wr[0] - 6, wr[1] - 2]), owner='none')
    unit('husk.spitter.0', 'unit.neutral.spitter', s([wr[0] - 2, wr[1] + 6]), owner='none')
    cache('crate.husk', s([wr[0] + 2, wr[1] - 6]), 'item.quickstep-spurs', kind='building.neutral.supply-crate')
    camp('husk', ['husk.0', 'husk.spitter.0'], wr, lootPool='loot.camp.easy')
    # The terrace at the top of the climb: thorn slingers among the berries.
    th = s(polar(*H, 60, 116))
    unit('thorns.0', 'unit.neutral.thorn-slinger', s([th[0] - 3, th[1]]), owner='none')
    unit('thorns.1', 'unit.neutral.thorn-slinger', s([th[0] + 4, th[1] + 2]), owner='none')
    camp('thorns', ['thorns.0', 'thorns.1'], th, lootPool='loot.camp.easy')
    hn = s(HORNETS)
    unit('hornets.guard.0', 'unit.neutral.hornet-guard', s([hn[0] - 4, hn[1] - 3]), owner='none')
    unit('hornets.wasp.0', 'unit.neutral.needle-wasp', s([hn[0] + 3, hn[1] - 4]), owner='none')
    unit('hornets.mother.0', 'unit.neutral.nest-mother', s([hn[0], hn[1] + 2]), owner='none')
    camp('hornets', ['hornets.guard.0', 'hornets.wasp.0', 'hornets.mother.0'], hn, aggro=6, leash=10,
         fixedDrops=['item.thornband', 'item.restoration-draught'])
    # The rim's picket, where the Hollow opens below.
    unit('feral.rim.1', 'unit.ants.warrior', s(polar(*H, 55, 28)), owner='player.8', **feral)
    unit('feral.rim.2', 'unit.ants.warrior', s(polar(*H, 59, 22)), owner='player.8', **feral)
    # The chamber: rubble across its neck, the survivors and a spring inside.
    rb = polar(*H, 79, CHAMBER_A)
    unit('rubble', 'building.neutral.rubble', lattice(rb),
         owner='none', rot=RUBBLE_ROT, initialState={'health': 260})
    unit('survivor.1', 'unit.ants.warrior', P['s1'], owner='player.3', activation='script')
    unit('survivor.2', 'unit.ants.warrior', P['s2'], owner='player.3', activation='script')
    unit('survivor.3', 'unit.ants.archer', P['s3'], owner='player.3', activation='script')
    unit('nurse', 'unit.ants.settler', P['nurse'], owner='player.3', activation='script')
    sp = polar(*H, 97, CHAMBER_A + 2)
    unit('chamber.spring', 'building.neutral.sap-spring', lattice(sp),
         owner='none', rot=0)
    # The Moonlit Hollow: the lantern at the shrine, a wisp asleep beside it.
    unit('lantern', 'item.broodkeeper-lantern', s(SECRET, 1.2), owner='none')
    wi = s([SECRET[0] + 4, SECRET[1] + 2], 1.5)
    unit('wisp.0', 'unit.neutral.willow-wisp', wi, owner='none')
    camp('wisp', ['wisp.0'], wi, aggro=2, leash=6, aggression='passive', lootPool='loot.camp.medium')
    # The frog on the lily pool's bank, and the Heartseed it leaves.
    fr = s([LILY[0] - 13, LILY[1] - 6], 1.2)
    unit('frog', 'unit.neutral.tree-frog', fr, owner='none')
    unit('heartseed', 'item.heartseed', [fr[0], fr[1] + 1], owner='none', activation='script')
    camp('frog', ['frog'], fr, aggro=2, leash=15, aggression='passive')
    # The Hollow: the gate at the foot of the way down, ferals among the pools, Ashka by
    # the deep pool, two of the brood at the nest.
    down = polar(*H, HOLLOW_R - 24, -34)
    for k, (dx, dz, kind) in enumerate(((-6, 2, 'warrior'), (6, -2, 'warrior'), (0, 6, 'burster'))):
        unit(f'feral.gate.{k + 1}', 'unit.ants.' + kind, s([down[0] + dx, down[1] + dz], 1.5), owner='player.8',
             **feral)
    unit('feral.pools.1', 'unit.ants.burster', s([POOL[0] + 10, POOL[1] + 18], 1.5), owner='player.8', **feral)
    unit('feral.east.1', 'unit.ants.warrior', s(polar(*H, 30, 20), 1.5), owner='player.8', **feral)
    unit('feral.east.2', 'unit.ants.archer', s(polar(*H, 34, 32), 1.5), owner='player.8', **feral)
    nest = NEST
    unit('feral.nest.1', 'unit.ants.warrior', s([nest[0] - 14, nest[1] + 8], 1.5), owner='player.8',
         appearance={'scale': 1.1})
    unit('feral.nest.2', 'unit.ants.warrior', s([nest[0] - 6, nest[1] + 14], 1.5), owner='player.8',
         appearance={'scale': 1.1})
    unit('ashka', 'unit.ants.reaver-queen', s([POOL[0] + 4, POOL[1] - 16], 2.5), owner='player.8')

    clear_round(c, [e['position'] for e in E], [ROAD_LINE, CLIMB, RIM_ROAD,
                                                lip(HOLLOW_R + 2, -46, -26, 4)] + PATH_LINES)
    clear_stage(c, [P[k] for k in ('sentry_q', 'sentry_t', 'sentry_fall', 'webs_q', 'webs_t', 'kesh', 'rim_q', 'rim_t',
                                   'q_chamber', 'nurse', 'ashka_meet', 'walk1', 'tiv_meet')])
    R = lambda id_, at, r: {'id': id_, 'x': round(at[0]), 'y': round(at[1]), 'radius': r}
    regions = [R('start', hero_start, 24), R('mushrooms', MUSHROOMS, 22), R('ford', FORD, 18),
               R('sentry', P['sentry_q'], 12), R('junction', JUNCTION, 16), R('webs', WEBS, 22),
               R('sick', FALLS, 26), R('spring', SPRING, 14), R('husk', WRECK, 18), R('terrace', th, 18),
               R('hornets', HORNETS, 14), R('glade', SECRET, 10), R('rim', rim, 16), R('chamber', CHAMBER, 12),
               R('hollow', down, 18), R('nest', [POOL[0] + 10, POOL[1] - 4], 28), R('frog', fr, 10)]
    q = P['walk1']
    cameras = [
        cam('open-road', q, [q[0] - 30, q[1] + 6], 38, 12, height=2),
        cam('open-follow', P['walk1'], [P['walk1'][0] - 10, P['walk1'][1] + 30], 54, 30, height=2),
        cam('open-wide', P['walk2'], [P['walk2'][0] - 18, P['walk2'][1] + 40], 80, 42, height=0, fov=40),
        cam('sentry', P['sentry_q'], [P['sentry_q'][0] - 12, P['sentry_q'][1] + 30], 44, 36),
        cam('webs', [WEBS[0] + 4, WEBS[1]], [WEBS[0] + 40, WEBS[1] + 12], 46, 30),
        cam('rim-wide', [H[0] + 8, H[1] - 6], [rim[0] + 6, rim[1] + 20], 82, 34, height=0, fov=42),
        cam('chamber', CHAMBER, [CHAMBER[0] - 6, CHAMBER[1] + 26], 40, 48),
        cam('hollow-wide', [POOL[0] + 14, POOL[1] - 4], [down[0], down[1] + 10], 72, 36, height=0, fov=42),
        cam('ashka', P['ashka_meet'], [P['ashka_meet'][0] + 20, P['ashka_meet'][1] + 24], 34, 18, height=4, fov=38),
        cam('closing', P['ashka_meet'], [P['ashka_meet'][0] + 20, P['ashka_meet'][1] - 20], 30, 16, height=3, fov=30),
        cam('frog', fr, [fr[0] + 4, fr[1] + 16], 16, 22, fov=34),
    ]
    objective = lambda id_, **extra: dict({'id': id_, 'title': f'objective.hollow-brood.{id_}.title',
                                           'description': f'objective.hollow-brood.{id_}.description'}, **extra)
    players = [{'player': 8, 'race': 'ants', 'team': 'enemy', 'vision': False, 'color': '#8a7f96',
                'ai': {'behaviour': 'passive'}},
               {'player': 3, 'race': 'ants', 'team': 'ally', 'ai': {'behaviour': 'passive', 'dormant': True}},
               {'player': 4, 'race': 'ants', 'team': 'ally', 'ai': {'behaviour': 'passive', 'dormant': True}}]
    section = {'objectives': [objective('reach'), objective('survivors'), objective('ashka'),
                              objective('patrol', optional=True)],
               'regions': regions, 'players': players, 'cameras': cameras}
    c.call('edit', label='The Hollow Brood: units, camps and the mission', commands=[
        {'op': 'set', 'document': D, 'pointer': '/entities', 'value': E},
        {'op': 'set', 'document': D, 'pointer': '/camps', 'value': camps},
        {'op': 'set', 'document': D, 'pointer': '/mission', 'value': section},
        {'op': 'set', 'document': D, 'pointer': '/landscape', 'value': {'environment': {
            'hour': 18.5, 'playing': True, 'weather': {'kind': 'enchantedForest'}, 'dayMinutes': 240}}},
    ])
    c.call('save', force=True)
    lua = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'hollow_brood.lua')).read()
    points = '\n'.join(f'  {k} = {{ {v[0]}, {v[1]} }},' for k, v in sorted(P.items()))
    lua = lua.replace('-- POINTS --', points)
    fx = {k: effect(f'effect.scene.{k.replace("_", "-")}') for k in ('sentry_falls', 'ashka_rises', 'ashka_falls')}
    lua = lua.replace('-- FX --', '\n'.join(f'  {k} = "{v}",' for k, v in fx.items() if v))
    open(MISSION, 'w').write(lua)
    print('mission written:', len(E), 'entities,', len(camps), 'camps,', len(regions), 'regions')


def blockers():
    """Each scenery id with blockers, and the radius they reach at scale 1."""
    import glob
    out = {}
    for f in glob.glob(os.path.join(ROOT, 'base', 'scenery', '**', '*.json'), recursive=True):
        d = json.load(open(f))
        b = d.get('blockers') or ([d['blocker']] if d.get('blocker') else [])
        if b:
            out[d['id']] = max(math.hypot(x.get('x', 0), x.get('z', 0)) + max(x['width'], x['depth']) / 2 for x in b)
    return out


SET_PIECES = ('hornet-nest', 'beetle-husk', 'hollow-nest', 'broodkeepers-shrine', 'snail-shell', 'mega-mushroom',
              'collapsed-mound', 'leaf-oak', 'road.arch')


def clear_round(c, spots, lines):
    """Takes away any scenery whose blockers crowd a placed unit or building, or the road."""
    reach = blockers()
    objects = c.call('read_document', document=SC)['value']['objects']
    kept = []
    for o in objects:
        r = reach.get(o['asset'])
        if r is not None and not any(k in o['asset'] for k in SET_PIECES):
            r *= o.get('scale', 1)
            if any(math.hypot(o['x'] - p['x'], o['z'] - p['y']) < r + 3 for p in spots):
                continue
            if 'road.' not in o['asset'] and near_line(o['x'], o['z'], lines, r + 3):
                continue
        kept.append(o)
    print('cleared', len(objects) - len(kept), 'blocking pieces round the units and the road')
    c.call('edit', label='The Hollow Brood: room round the units', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': kept}])


TALL_PIECES = ('stone-01', 'stone-02', 'stone-04', 'stone-05', 'stone-06', 'column', 'treetrunk', 'treeroot', 'tree-0',
               'giants-', 'mega-', 'glow-mushrooms-tall', 'plant-03', 'plant-05', 'plant-06', 'bush-', 'hollow-web',
               'collapsed-mound', 'cocoon')


def clear_stage(c, spots, r=10):
    """Takes tall pieces away from where scenes stand their actors, so close shots see faces."""
    objects = c.call('read_document', document=SC)['value']['objects']
    kept = [o for o in objects if not (any(k in o['asset'] for k in TALL_PIECES)
                                       and any(math.hypot(o['x'] - p[0], o['z'] - p[1]) < r for p in spots))]
    print('cleared', len(objects) - len(kept), 'tall pieces from the scenes\' marks')
    c.call('edit', label='The Hollow Brood: room for the scenes', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': kept}])


def lattice(p):
    """A building's middle on the 2-cell building lattice."""
    return [math.floor(p[0] / 2) * 2 + 0.5, math.floor(p[1] / 2) * 2 + 0.5]


def road_s(road, p):
    k = min(range(len(road)), key=lambda i: math.hypot(road[i][0] - p[0], road[i][1] - p[1]))
    return sum(math.hypot(b[0] - a[0], b[1] - a[1]) for a, b in zip(road[:k], road[1:k + 1]))


if __name__ == '__main__':
    c = mcp.Client()
    if '--fresh' in sys.argv:
        c.call('edit', label='The Hollow Brood: playable area, a night walk', commands=[
            {'op': 'set', 'document': D, 'pointer': '/bases', 'value': []},
            {'op': 'set', 'document': D, 'pointer': '/entities', 'value': []},
            {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
            {'op': 'set', 'document': D, 'pointer': '/playable',
             'value': {'x': B, 'z': B, 'width': SIZE - 2 * B, 'height': SIZE - 2 * B}},
        ])
    if '--dress' not in sys.argv and '--mission' not in sys.argv:
        terrain(c)
    out = os.environ.get('PICTURE', '/tmp/hollow-brood.png')
    c.picture(M, out, scale=2)
    print('picture', out)
    if '--terrain' in sys.argv:
        c.call('save', force=True)
        sys.exit(0)
    if '--mission' not in sys.argv:
        dress(c)
    mission_section(c)
    print(c.call('problems'))
