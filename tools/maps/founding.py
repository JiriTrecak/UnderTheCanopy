"""Authors Founding (Prologue, Mission Two) in the Enchanted Forest (D194) through the editor's
MCP tools, so everything it makes is ordinary editable content: blocks, outlines, rivers,
ramps, paint, patches, scatter, placed scenery, units and the mission section.

A morning base mission (480 cells, x east, z south, playable 32-448):
- the glade in the south-middle, where the column arrives up the south road and the Queen
  plants her standard on a mossy rise; two mouths open north onto the stream valley;
- the stream valley across the map's middle: a clear stream from the east edge, an east
  ford, a pool with an island and a sandbar crossing, and the falls where it drops into the
  ravine running west;
- north of the stream the feral ridge (north-east, up its ramps) and the hornets' plateau
  (north, a dead end), the north meadow between them;
- across the ravine in the north-west the den, sunk round its glowing pool, reached over the
  root bridge from the west woods;
- the west woods and Oleander's road; the south-west fern gullies (the bog, the stragglers'
  hollow); the sap spring's hollow by the south road; the mushroom circle;
- the south-east crossroads and the Peddler, the Rootbound pocket, the stag's clearing and
  the dew-spring nook behind rubble;
- a ledge beside the falls, its way down hidden in the ferns: someone's cache.

Run with your own server up (`CANOPY_MCP_PORT=7474 ./target/release/canopy mcp --data "$PWD"`,
the same variable for this client): `CANOPY_MCP_PORT=7474 python3 tools/maps/founding.py`.
`--terrain` stops after the ground and saves a picture (PICTURE); `--dress` redresses on the
saved ground; `--mission` writes only the mission."""
import json, math, os, random, sys, time, zlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'founding'
SIZE = 480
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


def smooth(points, n=6):
    """A Catmull-Rom line through points, n samples a stretch."""
    p = [points[0]] + [list(q) for q in points] + [points[-1]]
    out = []
    for i in range(1, len(p) - 2):
        p0, p1, p2, p3 = p[i - 1], p[i], p[i + 1], p[i + 2]
        for k in range(n):
            t = k / n
            out.append([round(0.5 * ((2 * p1[j]) + (-p0[j] + p2[j]) * t + (2 * p0[j] - 5 * p1[j] + 4 * p2[j] - p3[j]) * t * t
                                     + (-p0[j] + 3 * p1[j] - 3 * p2[j] + p3[j]) * t ** 3), 2) for j in (0, 1)])
    out.append(list(points[-1]))
    return out


def band(line, widths, n=4, every=1):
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
    return left[::every] + right[::-1][::every]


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


# ---------------------------------------------------------------------------------------
# The places. Levels: the lands 3 (9 m), the stream valley and the gullies 2, the den 1,
# the ravine's floor 0, the ridge and the hornets' plateau 5.

LANDS = 3
GLADE = (250, 330)
NEST = (246.5, 330.5)
RISE = (284, 360)              # the mossy rise the Queen plants her standard on
ARRIVAL = [[250, 470], [250, 440], [251, 412], [252, 392]]
MOUTH_W, MOUTH_E = (214, 248), (312, 250)   # the glade's two mouths onto the valley
SPRING = (326, 316)            # the substance spring at the glade's east edge
ALATE = (190, 292)             # the sleeping Alate's flower bed
MEET = (176, 334)              # where Oleander meets the Queen
WEST_GATE = (40, 334)          # Oleander's road comes in from the west

# The stream valley, east edge to the falls; the pool with its island; the east ford.
VALLEY = [[462, 198], [420, 204], [380, 199], [340, 206], [300, 208], [262, 212], [228, 206], [200, 202]]
VALLEY_W = [70, 72, 70, 66, 74, 72, 66, 54]
POOL = (276, 209)
ISLAND = (279, 208)
SANDBAR = [[271, 228], [275, 218], [279, 208], [283, 198], [287, 189]]
FORD = (394, 202)
FALLS = (190, 202)             # the brink
VALLEY_SURFACE = 5.66
RAVINE_SURFACE = -0.34
RIVER_EAST = [[470, 199], [440, 203], [416, 201], [FORD[0] + 8, 202], [FORD[0] - 6, 201], [370, 200], [345, 205],
              [318, 207], [298, 208]]
RIVER_WEST = [[256, 212], [238, 209], [218, 205], [202, 203], [192, 202], [186, 202], [178, 202]]
RAVINE = [[198, 202], [180, 201], [152, 199], [122, 201], [92, 197], [62, 199], [30, 198], [4, 198]]
RAVINE_W = [26, 40, 44, 46, 44, 44, 44, 44]
RAVINE_RIVER = [[178, 202], [160, 200], [140, 200], [125, 200]]   # into the bridge's roots
RAVINE_RIVER_W = [[92, 198], [70, 198], [40, 198], [0, 198]]       # out from under them
LEDGE = [[204, 230], [192, 226], [178, 222], [164, 222]]   # a shelf at the valley's level beside the falls
CACHE = (168, 222)

# Over the ravine: the root bridge, the north-west landing and the den.
BRIDGE = [[110, 244], [109, 222], [108, 200], [107, 178], [106, 160]]
DEN = (92, 100)
DEN_POOL = (74, 92)
LANDING = (108, 160)

# North of the stream.
RIDGE = (380, 92)
HORNETS = (230, 84)
MEADOW = (300, 132)            # the north meadow between them

# The south-west: the bog, the stragglers' hollow (one gully), the sap spring, the mushrooms.
GULLY = [[128, 372], [104, 392], [82, 410], [62, 428], [50, 440]]
GULLY_W = [26, 50, 44, 26, 34]
BOG = (100, 398)
BOG_POND = (84, 412)
STRAYS = (52, 436)
SAP = (186, 428)
MUSHROOMS = (148, 384)

# The south-east.
CROSSROADS = (360, 410)
ROOTBOUND = (412, 300)
STAG = (424, 362)
NOOK = (428, 438)

# The ways (open ground through the forest).
WEST_ROAD = [list(WEST_GATE), [80, 330], [120, 334], [150, 334], list(MEET)]
BRIDGE_ROAD = [[124, 330], [116, 300], [111, 266], [110, 244]]
SE_ROAD = [[252, 424], [290, 424], [330, 416], list(CROSSROADS)]
ROOT_ROAD = [list(CROSSROADS), [372, 384], [392, 350], [404, 322], list(ROOTBOUND)]
WAYS = [
    WEST_ROAD, BRIDGE_ROAD, SE_ROAD, ROOT_ROAD,
    [[150, 334], [150, 360], list(MUSHROOMS)],                   # the mushroom circle
    [list(MUSHROOMS), [138, 376], [128, 374]],                   # on to the gully's head
    [[244, 420], [214, 424], [200, 426]],                        # the sap spring's hollow
    [[392, 352], [410, 358], list(STAG)],                        # the stag's clearing
]
NOOK_WAY = [[370, 418], [392, 426], [410, 434], list(NOOK)]       # narrow, behind rubble
STANDS = (((206, 140), 20, 41), ((262, 150), 11, 42), ((436, 160), 16, 43), ((300, 66), 14, 44), ((330, 168), 9, 45),
          ((200, 44), 18, 46))


def terrain(c):
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)

    if call('map_outlines', op='list')['outlines']:
        raise SystemExit('The map has outlines: rebuild from a fresh server with the terrain files removed.')
    call('map_blocks', op='flat')
    whole = dict(**{'from': [-15.9, -15.9]}, to=[SIZE + 15.9, SIZE + 15.9])
    call('map_blocks', op='level', level=LANDS, **whole)
    call('map_blocks', op='paint', kind='wall', **whole)
    # Open ground: the glade, the arrival road, the mouths, the ways and their clearings.
    call('map_blocks', op='paint', points=blob(*GLADE, 84, n=24, squash=0.82, seed=1, wobble=0.1), fill=True,
         kind='ground')
    call('map_blocks', op='paint', points=smooth(ARRIVAL), radius=15, kind='ground')
    for mouth in (MOUTH_W, MOUTH_E):
        call('map_blocks', op='paint', points=smooth([[mouth[0], 290], [mouth[0], mouth[1] - 10]]), radius=22,
             kind='ground')
    for way in WAYS:
        call('map_blocks', op='paint', points=smooth(way), radius=9, kind='ground')
    call('map_blocks', op='paint', points=smooth(NOOK_WAY), radius=4, kind='ground')
    for (x, z), r, seed in ((WEST_GATE, 18, 2), (MEET, 14, 3), (MUSHROOMS, 18, 4), (SAP, 16, 5), (CROSSROADS, 22, 6),
                            (ROOTBOUND, 28, 7), (STAG, 16, 8), (NOOK, 13, 9), ((112, 252), 16, 10),
                            ((128, 374), 14, 11), ((200, 426), 12, 12)):
        call('map_blocks', op='paint', points=blob(x, z, r, n=16, seed=seed, wobble=0.12), fill=True, kind='ground')
    # North of the stream: the meadow lands and the landing beyond the bridge.
    call('map_blocks', op='paint', points=blob(318, 118, 128, n=28, squash=0.5, seed=13, wobble=0.1), fill=True,
         kind='ground')
    call('map_blocks', op='paint', points=blob(*LANDING, 22, n=16, seed=14, wobble=0.1), fill=True, kind='ground')
    # Stands of forest left in the north lands, so its ways run between them.
    for (x, z), r, seed in STANDS:
        call('map_blocks', op='paint', points=blob(x, z, r, n=14, seed=seed, wobble=0.18), fill=True, kind='wall')

    def outline(points, level, kind='ground', **kw):
        return call('map_outlines', op='create', points=points, level=level, kind=kind, **kw)['id']

    ridge = outline(blob(*RIDGE, 64, n=26, squash=0.82, seed=21, wobble=0.1), 5)
    hornets = outline(blob(*HORNETS, 34, n=20, squash=0.9, seed=22, wobble=0.12), 5)
    den = outline(blob(*DEN, 50, n=24, squash=0.9, seed=23, wobble=0.1), 1)
    gully = outline(band(GULLY, GULLY_W), 2)
    sap = outline(blob(*SAP, 17, n=16, seed=24, wobble=0.12), 2)
    valley = outline(band(VALLEY, VALLEY_W, every=2), 2)
    outline(band(RAVINE, RAVINE_W, every=2), 0)
    outline(band(LEDGE, [7, 8, 10, 10]), 2)
    outline(band(BRIDGE, [22, 22, 21, 22, 24]), LANDS)

    # The ramps: the glade's mouths and the north's ways into the valley, the ridge's two and
    # the hornets' one down onto the lands, the den's in from the landing, the gully's and the
    # sap hollow's in from the lands, the ledge's hidden one in from the valley's brink.
    shapes = {o['id']: o['points'] for o in call('map_outlines', op='list')['outlines']}
    ramps = [
        (dict(id=valley, direction='in', width=34, length=14), (MOUTH_W[0], 236)),
        (dict(id=valley, direction='in', width=30, length=14), (MOUTH_E[0], 240)),
        (dict(id=valley, direction='in', width=26, length=14), (290, 172)),
        (dict(id=valley, direction='in', width=30, length=14), (370, 165)),
        (dict(id=ridge, width=28, length=24), (340, 136)),
        (dict(id=ridge, width=20, length=24), (316, 86)),
        (dict(id=hornets, width=18, length=22), (264, 92)),
        (dict(id=den, direction='in', width=22, length=22), (104, 150)),
        (dict(id=gully, direction='in', width=16, length=12), (128, 368)),
        (dict(id=sap, direction='in', width=12, length=10), (198, 418)),
    ]
    for kw, target in ramps:
        share = share_at(shapes[kw['id']], target)
        done = False
        for edges in ('natural', 'straight'):
            for nudge in (0, 0.01, -0.01, 0.02, -0.02, 0.03, -0.03, 0.05, -0.05):
                try:
                    call('map_outlines', op='add_ramp', at=round((share + nudge) % 1, 4), edges=edges, **kw)
                    print('ramp', kw['id'], target, edges, 'at', round(share + nudge, 3))
                    done = True
                    break
                except RuntimeError as e:
                    last = e
            if done:
                break
        if not done:
            print('NO RAMP', kw['id'], target, last)

    # The water: the stream in two reaches round the pool, the pool and its sandbar crossing,
    # the island over them; the falls and the ravine's river; the bog's pond, the den's pool.
    depths = [1.0, 1.0, 1.0, 0.35, 0.35, 1.0, 1.0, 1.0, 1.0]
    call('map_rivers', op='create', points=RIVER_EAST, width=[16, 16, 15, 18, 18, 15, 15, 16, 16], depth=depths,
         surface=[VALLEY_SURFACE] * len(RIVER_EAST))
    call('map_rivers', op='create', points=RIVER_WEST, width=[16, 15, 14, 14, 14, 14, 14],
         depth=[1.0] * len(RIVER_WEST),
         surface=[VALLEY_SURFACE] * 5 + [VALLEY_SURFACE - 0.06, RAVINE_SURFACE])
    for line in (RAVINE_RIVER, RAVINE_RIVER_W):
        call('map_rivers', op='create', points=line, width=[14, 12, 12, 12], depth=[1.2] * len(line),
             surface=[RAVINE_SURFACE] * len(line))
    outline(blob(*POOL, 26, n=22, squash=0.66, seed=31, wobble=0.12), 2, 'water', surface=VALLEY_SURFACE, depth=1.1)
    outline(band(SANDBAR, [10, 10, 11, 10, 10]), 2, 'water', surface=VALLEY_SURFACE, depth=0.35)
    outline(blob(*ISLAND, 7, n=12, squash=0.8, seed=32, wobble=0.15), 2)
    outline(blob(*BOG_POND, 13, n=16, squash=0.75, seed=33, wobble=0.15, turn=0.5), 2, 'water',
            surface=VALLEY_SURFACE, depth=0.7)
    outline(blob(*DEN_POOL, 15, n=16, squash=0.8, seed=34, wobble=0.15), 1, 'water', surface=2.66, depth=1.0)
    # The mossy rise in the glade, where the standard stands.
    call('map_hills', op='create', points=blob(*RISE, 13, n=14, squash=0.8, seed=35, wobble=0.1), height=1.6,
         falloff=7)




# ---------------------------------------------------------------------------------------
# Dressing: ordinary content (patches, scatter strokes, paint, placed scenery).

from silver_lake import Ground, noise, _hash, near_line, weather   # the saved grids, read the same way

EARTH, STONE, MOSS, LITTER, PEBBLES, PAVING = 1, 2, 4, 6, 7, 8
SCENERY = []
drng = random.Random(19)
SCENERY_IDS = None


def has(asset):
    """Whether the content has the scenery piece (this mission's own pieces are made alongside)."""
    global SCENERY_IDS
    if SCENERY_IDS is None:
        import glob
        SCENERY_IDS = set()
        for f in glob.glob(os.path.join(ROOT, 'base', 'scenery', '**', '*.json'), recursive=True):
            try:
                SCENERY_IDS.add(json.load(open(f)).get('id'))
            except (ValueError, AttributeError):
                pass
    return asset in SCENERY_IDS


def put(asset, x, z, yaw=None, scale=1.0, **extra):
    if '.' not in asset:
        asset = 'scenery.ancient.' + asset
    if not has(asset):
        return False
    o = {'id': f'dress.{len(SCENERY)}', 'asset': asset, 'x': round(x, 2), 'z': round(z, 2),
         'yaw': round(drng.uniform(0, TAU) if yaw is None else yaw, 3), 'scale': round(scale, 3)}
    o.update(extra)
    SCENERY.append(o)
    return True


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
    """The closed forest floor (not water) as rings, sampled every `step` metres."""
    w = h = (SIZE + 32) // step
    mask = []
    for j in range(h):
        for i in range(w):
            x, z = -16 + (i + 0.5) * step, -16 + (j + 0.5) * step
            mask.append(ground.depth(x, z) > 0 and not ground.wet(x, z))
    return [simplify(r, 0.9) for r in loops(mask, w, h, step) if len(r) > 8]


WAY_LINES = [smooth(w) for w in WAYS] + [smooth(ARRIVAL), smooth(NOOK_WAY)]
BASES = {
    'glade': NEST,
    'glade-west': (204.5, 352.5),
    'bog': (110.5, 392.5),
    'rootbound': (414.5, 296.5),
    'meadow': (298.5, 134.5),
    'den': (110.5, 112.5),
}
PLACES = [GLADE, RISE, SPRING, ALATE, MEET, WEST_GATE, POOL, FORD, FALLS, CACHE, DEN, LANDING, RIDGE, HORNETS,
          MEADOW, BOG, STRAYS, SAP, MUSHROOMS, CROSSROADS, ROOTBOUND, STAG, NOOK] + list(BASES.values())


def on_way(x, z, r):
    return near_line(x, z, WAY_LINES, r)


def in_base(x, z, extra=0.0):
    """Within a base's building ground (the glade's colony keeps a wide ring)."""
    return any(math.hypot(x - a, z - b) < (58 if k == 'glade' else 22) + extra for k, (a, b) in BASES.items())


def dress_frame(c, ground):
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)
    for p in call('map_patch', op='list').get('patches', []):
        call('map_patch', op='delete', id=p['id'])
    rings = forest_rings(ground)
    print(len(rings), 'forest rings')
    call('map_patch', op='create', recipe='patch.ancient-grove', outline=rings, seed=3, density=2.4)


def clumps(c, ground):
    """Doodads crowd the forest's edge along the open ground, the ways and bases left clear."""
    cr = random.Random(55)
    made = 0
    def scatter(set_id, q, r, density, scale=None):
        extra = {'scale': scale} if scale else {}
        c.call('map_scatter', map=M, op='scatter', set=set_id, points=[q], radius=r, density=density,
               seed=cr.randint(1, 10 ** 6), **extra)
    step = 6
    for gz in range(5, SIZE // step - 4):
        for gx in range(5, SIZE // step - 4):
            x, z = gx * step + cr.uniform(-3, 3), gz * step + cr.uniform(-3, 3)
            if ground.depth(x, z) > 0 or ground.wet(x, z):
                continue
            if ground.clear(x, z) > 6 or cr.random() < 0.25:
                continue
            if on_way(x, z, 8) or in_base(x, z) or any(math.hypot(x - a, z - b) < 10 for a, b in PLACES):
                continue
            q = [x, z]
            pick = cr.random()
            if pick < 0.36:
                scatter('scatter.ancient-ferns', q, cr.uniform(4, 7), 0.6, [3.0, 5.5])
            elif pick < 0.58:
                scatter('scatter.ancient-flowers', q, cr.uniform(4, 7), 0.55, [4.0, 6.5])
            elif pick < 0.66:
                scatter('scatter.ancient-rubble', q, cr.uniform(3, 5), 0.5, [2.0, 3.5])
            elif pick < 0.76:
                for k in range(cr.randint(3, 6)):
                    a, d = cr.uniform(0, TAU), cr.uniform(0, 3.5)
                    put(cr.choice(['mushrooms-01-01', 'mushrooms-01-02', 'mushrooms-01-03', 'mushrooms-02-01',
                                   'mushrooms-02-02', 'mushrooms-03-01', 'mushrooms-03-02', 'mushrooms-03-03']),
                        x + d * math.cos(a), z + d * math.sin(a), scale=cr.uniform(4, 8))
            elif pick < 0.84:
                log = cr.choice(['treetrunk-01', 'treetrunk-02', 'treetrunk-03', 'treetrunk-04', 'treetrunk-05',
                                 'scenery.woodland-hollow-log', 'scenery.woodland-fallen-log'])
                put(log, x, z, scale=cr.uniform(1.0, 1.4) if log.startswith('scenery.') else cr.uniform(3, 4.5))
                scatter('scatter.ancient-ferns', q, 5, 0.3)
            elif pick < 0.92:
                for k in range(cr.randint(2, 4)):
                    a, d = cr.uniform(0, TAU), cr.uniform(0, 4)
                    put(cr.choice(['stone-01', 'stone-02', 'stone-04', 'stone-06', 'stone-01-v13']),
                        x + d * math.cos(a), z + d * math.sin(a), scale=cr.uniform(2.2, 4.5))
                scatter('scatter.ancient-ferns', q, 5, 0.35)
            else:
                scatter('scatter.ancient-flowers', q, cr.uniform(5, 8), 0.6, [4.0, 6.5])
            made += 1
    print(made, 'clumps')


def cliffs_and_banks(c):
    """Ferns, rubble and roots along every cliff's foot and lip; reeds, ferns, stones and
    flowers along the stream, the ravine's river and the ponds."""
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)
    seed = 100
    edges = [o['points'] + [o['points'][0]] for o in call('map_outlines', op='list')['outlines']
             if o.get('kind') in ('ground', None)]
    for line in edges:
        for mode in ('foot', 'rim'):
            seed += 7
            call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=line, radius=8, density=0.45,
                 mode=mode, reach=4, seed=seed)
            if mode == 'foot':
                call('map_scatter', op='scatter', set='scatter.ancient-rubble', points=line, radius=8,
                     density=0.3, mode='foot', reach=5, seed=seed + 1)
                call('map_scatter', op='scatter', set='scatter.ancient-roots', points=line, radius=8,
                     density=0.1, mode='foot', reach=5, seed=seed + 2)
    for line in (RIVER_EAST, RIVER_WEST, RAVINE_RIVER, RAVINE_RIVER_W):
        seed += 11
        call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=line, radius=20, density=0.6,
             mode='bank', reach=6, seed=seed)
        call('map_scatter', op='scatter', set='scatter.ancient-reeds', points=line, radius=16, density=0.8,
             mode='bank', reach=2, seed=seed + 1)
        call('map_scatter', op='scatter', set='scatter.ancient-rubble', points=line, radius=18, density=0.2,
             mode='bank', reach=3, seed=seed + 2)
        call('map_scatter', op='scatter', set='scatter.ancient-flowers', points=line, radius=18, density=0.35,
             mode='bank', reach=7, seed=seed + 3)


def paint_ground(c, ground):
    pr = random.Random(77)
    def dab(layer, points, r, s, falloff=0.9, grain=0.5):
        c.call('map_paint', map=M, layer=layer, points=[[round(x, 2), round(z, 2)] for x, z in points],
               radius=round(r, 2), strength=round(min(1.0, s), 3), falloff=falloff, noise=grain)
    step = 22
    for gz in range(-1, SIZE // step + 2):
        for gx in range(-1, SIZE // step + 2):
            x, z = gx * step + pr.uniform(-8, 8), gz * step + pr.uniform(-8, 8)
            if not (-14 < x < SIZE + 14 and -14 < z < SIZE + 14) or ground.wet(x, z):
                continue
            moss, earth, litter = noise(x, z, 1, 120), noise(x, z, 2, 80), noise(x, z, 3, 90)
            if ground.depth(x, z) >= 1:
                dab(LITTER, [(x, z)], pr.uniform(22, 32), 0.45 + 0.4 * litter, falloff=1.0, grain=0.2)
                if moss > 0.5:
                    dab(MOSS, [(x, z)], pr.uniform(18, 26), 0.45, falloff=1.0, grain=0.2)
                continue
            if ground.clear(x, z) < 10:
                dab(LITTER, [(x, z)], pr.uniform(12, 18), 0.25 + 0.4 * litter, falloff=1.0, grain=0.25)
            if moss > 0.45:
                dab(MOSS, [(x, z)], pr.uniform(18, 28), 0.3 + 1.4 * (moss - 0.45), falloff=1.0, grain=0.15)
    # The ways: worn earth; the colony's ground round the Nest paved soft; the rise mossy.
    for line in WAY_LINES:
        dab(EARTH, line, 6, 0.4, falloff=1.0, grain=0.3)
        dab(EARTH, line, 3, 0.7, falloff=0.7, grain=0.2)
    for k in range(40):
        x, z = polar(*GLADE, pr.uniform(20, 70), pr.uniform(0, 360))
        dab(pr.choice([MOSS, MOSS, LITTER, PEBBLES]), [(x, z)], pr.uniform(5, 10), pr.uniform(0.25, 0.5), falloff=1.0,
            grain=0.35)
    dab(PAVING, [NEST], 14, 0.55, falloff=0.7, grain=0.5)
    dab(EARTH, [NEST], 26, 0.35, falloff=1.0, grain=0.35)
    dab(MOSS, [RISE], 14, 0.8, falloff=0.8, grain=0.2)
    for at, r in ((CROSSROADS, 9), (WEST_GATE, 7)):
        dab(PAVING, [at], r, 0.6, falloff=0.6, grain=0.45)
    for line in (RIVER_EAST, RIVER_WEST, RAVINE_RIVER, RAVINE_RIVER_W):
        dab(PEBBLES, line, 11, 0.5, falloff=1.0, grain=0.25)
    print('painted')


TALL = {'tree-01': 8.7, 'tree-02': 11.7, 'tree-03': 15.0}
TAN = math.tan(math.radians(56))   # the game camera's pitch: it looks north, down at 56 degrees


def camera_safe(objects, ground):
    """The game camera looks north from the south: a tall tree hides the walkable ground
    north of it closer than its height over 1.48. Trees are cut down to what the ground
    north of them allows; those that would be bushes become bushes."""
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
    """Trees lean over the open ground from the forest's edge, giants stand deep in it."""
    tr = random.Random(29)
    spots = []
    for _ in range(90000):
        x, z = tr.uniform(-10, SIZE + 10), tr.uniform(-10, SIZE + 10)
        d = ground.depth(x, z)
        if d < 2.5 or ground.wet(x, z):
            continue
        if d < 9:
            gap = 10
        elif d > 6 and not (B - 4 < x < SIZE - B + 4 and B - 4 < z < SIZE - B + 4) and tr.random() < 0.3:
            gap = 32
        else:
            continue
        if all(math.hypot(x - a, z - b) > max(gap, g) for a, b, g in spots):
            spots.append((x, z, gap))
    # Inside the forest stands too, a little apart: a wood, not a lawn.
    for _ in range(40000):
        x, z = tr.uniform(B, SIZE - B), tr.uniform(B, SIZE - B)
        if ground.depth(x, z) < 9 or ground.wet(x, z):
            continue
        if all(math.hypot(x - a, z - b) > max(17, g) for a, b, g in spots):
            spots.append((x, z, 17))
    for x, z, gap in spots:
        if gap == 17:
            put(tr.choice(['tree-01', 'tree-02', 'tree-02', 'tree-03']), x, z, scale=tr.uniform(4.0, 6.5))
            continue
        if gap == 32:
            put(tr.choice(['tree-02', 'tree-03']), x, z, scale=tr.uniform(7.5, 10.5))
        else:
            put(tr.choice(['tree-01', 'tree-01', 'tree-02', 'tree-03']), x, z, scale=tr.uniform(2.8, 4.4))
    print(len(spots), 'trees')


def around(at, r, k, n, jitter=0.0, rr=drng):
    a = k * TAU / n + rr.uniform(-jitter, jitter)
    return at[0] + r * math.cos(a), at[1] + r * math.sin(a)


def facing(frm, to):
    """The yaw that turns a piece's front (+z) from `frm` towards `to`."""
    return math.atan2(to[0] - frm[0], to[1] - frm[1])


GLOW = ['glow-mushrooms', 'glow-mushrooms', 'glow-mushrooms-tall']
SMALL_STONES = ['stone-03', 'stone-03-v11', 'stone-03-v16', 'stone-03-v20', 'stone-03-v5']
BIG_STONES = ['stone-01', 'stone-02', 'stone-04', 'stone-06', 'stone-02-v9', 'stone-01-v13']
FLOWERS = ['flower-01-01', 'flower-01-02', 'flower-02', 'flower-03', 'flower-04', 'flower-06-01',
           'flower-06-02', 'flower-07-01', 'flower-07-02', 'flower-07-03', 'flower-08']
FERNS = ['plant-01-01', 'plant-01-02', 'plant-02-01', 'plant-04-01', 'plant-04-02', 'plant-09-01', 'plant-12-01']
WITHERED = ['scenery.hollow-withered-fern', 'scenery.hollow-withered-fern-tall', 'scenery.giants-withered']
PADS = ['lily-pad-a', 'lily-pad-b', 'lily-pad-c', 'lily-pad-d']
SICKLY = '#c9b8e8'


def glow_cluster(at, n, r, rr, scale=(7, 11), **extra):
    for k in range(n):
        a, d = rr.uniform(0, TAU), rr.uniform(0, r)
        put(rr.choice(GLOW), at[0] + d * math.cos(a), at[1] + d * math.sin(a), scale=rr.uniform(*scale), **extra)


def flower_bed(at, r, n, rr, ground, giants=True, effects=True):
    """A morning flower bed: the pack's flowers thick, giant dandelions and daisies over them
    where they exist, pollen and butterflies in the sun."""
    for k in range(n):
        a, d = rr.uniform(0, TAU), r * math.sqrt(rr.random())
        x, z = at[0] + d * math.cos(a), at[1] + d * math.sin(a)
        if ground.depth(x, z) > 0 or ground.wet(x, z) or on_way(x, z, 3):
            continue
        put(rr.choice(FLOWERS), x, z, scale=rr.uniform(3.8, 6.0))
    if giants:
        for k in range(max(1, n // 10)):
            a, d = rr.uniform(0, TAU), r * 0.7 * math.sqrt(rr.random())
            x, z = at[0] + d * math.cos(a), at[1] + d * math.sin(a)
            if ground.depth(x, z) == 0 and not ground.wet(x, z) and not on_way(x, z, 5):
                pick = rr.random()
                piece = ('scenery.founding.dandelion-clock' if pick < 0.35 else
                         'scenery.founding.dandelion' if pick < 0.6 else 'scenery.founding.daisy')
                put(piece, x, z, scale=rr.uniform(0.85, 1.15)) or put('flower-07-01', x, z, scale=rr.uniform(6, 8))
    if effects:
        extra = with_effect({}, 'effect.environment.pollen-drift')
        if rr.random() < 0.6:
            with_effect(extra, 'effect.environment.glade-butterflies')
        if extra:
            put('flower-02', at[0], at[1], scale=4.0, **extra)


def places(c, ground):
    """The set pieces, place by place."""
    pr = random.Random(91)

    # -- The glade: the mossy rise and the standard, flower beds round the edge, the morning
    #    light falling through, a ring of old waystones; the middle left for the colony.
    if not put('scenery.founding.standard', RISE[0], RISE[1], yaw=0.15, scale=1.2):
        put('column-01', RISE[0], RISE[1], scale=2.6)
    for k in range(9):
        x, z = around(RISE, pr.uniform(7, 9), k, 9, 0.2, pr)
        put(pr.choice(SMALL_STONES), x, z, scale=pr.uniform(1.0, 1.6))
    for k in range(10):
        x, z = around(RISE, pr.uniform(9, 13), k + 0.5, 10, 0.2, pr)
        put(pr.choice(FLOWERS), x, z, scale=pr.uniform(3.4, 4.6))
    for a in range(0, 360, 26):
        x, z = polar(*GLADE, pr.uniform(70, 80), a)
        z = GLADE[1] + (z - GLADE[1]) * 0.82
        if ground.depth(x, z) == 0 and not on_way(x, z, 6) and not any(
                math.hypot(x - m[0], z - m[1]) < 24 for m in ((MOUTH_W[0], 270), (MOUTH_E[0], 272))):
            flower_bed((x, z), pr.uniform(7, 11), 16, pr, ground, effects=pr.random() < 0.5)
    for at in ((214, 300), (262, 286), (300, 334), (230, 370), (266, 386)):
        put('flower-02', at[0], at[1], scale=3.0, **with_effect({}, 'effect.environment.glade-sunbeams'))
    for mouth in (MOUTH_W, MOUTH_E):
        for s in (-1, 1):
            put(pr.choice(['column-01', 'column-02', 'column-03-v0']), mouth[0] + s * 17, 262 + pr.uniform(-3, 3),
                scale=3.0)
            for k in range(4):
                put(pr.choice(FERNS), mouth[0] + s * pr.uniform(19, 26), 258 + pr.uniform(-6, 8),
                    scale=pr.uniform(3.2, 4.6))

    # -- The substance spring at the glade's east edge: raw and bright, violet caps round it.
    put('glow-lily-pads', SPRING[0], SPRING[1], scale=1.4, tint='#c9a8ff',
        **with_effect({'light': {'color': '#8a5cff', 'intensity': 1.6, 'range': 10}},
                      'effect.environment.substance-spring'))
    glow_cluster((SPRING[0] + 9, SPRING[1] - 6), 3, 2, pr, (6, 9), tint=SICKLY)
    glow_cluster((SPRING[0] + 6, SPRING[1] + 9), 3, 2, pr, (6, 9), tint=SICKLY)

    # -- The sleeping Alate's flower bed at the glade's north-west.
    for k in range(18):
        x, z = around(ALATE, pr.uniform(5, 11), k, 18, 0.15, pr)
        put(pr.choice(['flower-07-01', 'flower-07-02', 'flower-07-03', 'flower-06-01']), x, z, scale=pr.uniform(4.5, 6))
    put('flower-02', ALATE[0], ALATE[1] + 5, scale=3.0, **with_effect({}, 'effect.environment.pollen-drift'))

    # -- The arrival road: waystones at the glade's gate, ferns and flowers along.
    for s in (-1, 1):
        put('column-03', 250 + s * 18, 404, scale=3.2, yaw=pr.uniform(0, TAU))
    for k in range(14):
        z = 410 + k * 4
        for s in (-1, 1):
            if pr.random() < 0.6:
                put(pr.choice(FERNS + FLOWERS), 250 + s * pr.uniform(14, 19), z, scale=pr.uniform(3.2, 4.8))

    # -- The valley: the pool's island with its great toadstool, lily pads on the slow water,
    #    stepping stones on the sandbar, the east ford's stones and waystones.
    put('scenery.mega-mushroom', ISLAND[0] + 1, ISLAND[1], scale=0.95, yaw=0.6)
    for k in range(6):
        x, z = around(ISLAND, pr.uniform(3, 5), k, 6, 0.3, pr)
        put(pr.choice(FLOWERS), x, z, scale=pr.uniform(3, 4))
    for k in range(26):
        a, d = pr.uniform(0, TAU), pr.uniform(9, 24)
        x, z = POOL[0] + d * math.cos(a), POOL[1] + 0.66 * d * math.sin(a)
        if ground.wet(x, z) and not near_line(x, z, [smooth(SANDBAR)], 6):
            put(pr.choice(PADS), x, z, scale=pr.uniform(1.6, 2.8), elevation=VALLEY_SURFACE + 0.03,
                heightMode='absolute', tint='#79a69a')
    for at in ((POOL[0] - 16, POOL[1] - 6), (POOL[0] + 15, POOL[1] + 5)):
        put('scenery.shore-lily-pink', at[0], at[1], scale=1.0, elevation=VALLEY_SURFACE + 0.03, heightMode='absolute')
    for k, p in enumerate(smooth(SANDBAR, 3)):
        if k % 2 == 0 and math.hypot(p[0] - ISLAND[0], p[1] - ISLAND[1]) > 7:
            put(pr.choice(SMALL_STONES), p[0] + pr.uniform(-2.5, 2.5), p[1], scale=pr.uniform(1.6, 2.4))
    for k in range(-4, 5):
        put(pr.choice(SMALL_STONES), FORD[0] + pr.uniform(-1.2, 1.2) + k * 0.4, FORD[1] + k * 3.4,
            scale=pr.uniform(2.0, 2.8))
    for s in (-1, 1):
        for dx in (-9, 9):
            put(pr.choice(['column-01', 'column-02']), FORD[0] + dx, FORD[1] + s * 22, scale=3.0)

    # -- The falls: great boulders either side of the brink, spray and mist at the foot, ferns
    #    and moss on the ravine's lips; the ledge beside the falls, its way in hidden.
    for dz in (-12, 12):
        put(pr.choice(BIG_STONES), FALLS[0] + 2, FALLS[1] + dz, scale=pr.uniform(3.6, 4.6))
        put(pr.choice(SMALL_STONES), FALLS[0] - 1, FALLS[1] + dz * 0.75, scale=pr.uniform(1.6, 2.4))
    put('scenery.glade-waterfall', FALLS[0] - 4, FALLS[1], yaw=facing((FALLS[0] + 10, FALLS[1]), (FALLS[0] - 10, FALLS[1])),
        scale=0.44, elevation=RAVINE_SURFACE - 0.3, heightMode='absolute', tint='#e2f4ff')
    for dz in (-9, 9):
        put(pr.choice(['stone-01', 'stone-02']), FALLS[0] - 3, FALLS[1] + dz, scale=pr.uniform(4.0, 4.8))
    foot = (FALLS[0] - 11, FALLS[1])
    put('glow-lily-pads', foot[0], foot[1], scale=0.8, elevation=RAVINE_SURFACE + 0.04, heightMode='absolute',
        tint='#9fd8d0', **with_effect({}, 'effect.environment.falls-spray'))
    put('flower-02', CACHE[0] + 3, CACHE[1] - 1, scale=3.6)
    put('glow-flowers', CACHE[0] - 3, CACHE[1] + 1, scale=3.4)
    for k in range(7):
        put(pr.choice(['plant-03-01', 'plant-03-02', 'plant-05', 'plant-06']), LEDGE[0][0] - 1 + pr.uniform(-3, 3),
            LEDGE[0][1] + pr.uniform(-4, 4), scale=pr.uniform(3.6, 4.8))

    # -- The root bridge: giant roots along both sides, moss and ferns, the ravine below.
    line = smooth(BRIDGE, 4)
    for k in range(1, len(line) - 1, 3):
        (ax, az), (bx, bz) = line[k - 1], line[k + 1]
        d = math.hypot(bx - ax, bz - az) or 1
        nx, nz = -(bz - az) / d, (bx - ax) / d
        for s in (-1, 1):
            x, z = line[k][0] + s * nx * 10.5, line[k][1] + s * nz * 10.5
            put(pr.choice(['treeroot-01', 'treeroot-02', 'treeroot-04', 'treeroot-05']), x, z,
                yaw=math.atan2(bx - ax, bz - az) + pr.uniform(-0.3, 0.3), scale=pr.uniform(3.6, 4.8))
    put('scenery.giants-root', line[2][0] - 13, line[2][1] + 4, yaw=0.2, scale=0.9)
    put('scenery.giants-root', line[-3][0] + 13, line[-3][1] - 2, yaw=3.3, scale=0.85)

    # -- The den: its pool glowing with substance, everything round it withered; the brood's
    #    things lie about.
    put('glow-lily-pads', DEN_POOL[0], DEN_POOL[1], scale=2.6, elevation=2.66 + 0.04, heightMode='absolute',
        tint='#c9a8ff', **with_effect({'light': {'color': '#8a5cff', 'intensity': 2.0, 'range': 13}},
                                      'effect.environment.sick-pool'))
    for k in range(5):
        a, d = pr.uniform(0, TAU), pr.uniform(3, 11)
        x, z = DEN_POOL[0] + d * math.cos(a), DEN_POOL[1] + 0.8 * d * math.sin(a)
        if ground.wet(x, z):
            put('glow-lily-pads', x, z, scale=pr.uniform(2.0, 2.8), elevation=2.7, heightMode='absolute', tint='#c9a8ff')
    for k in range(24):
        a, d = pr.uniform(0, TAU), pr.uniform(18, 44)
        x, z = DEN[0] + d * math.cos(a), DEN[1] + 0.9 * d * math.sin(a)
        if ground.depth(x, z) == 0 and not ground.wet(x, z) and not in_base(x, z, -8):
            put(pr.choice(WITHERED + ['scenery.hollow-bleached-mushrooms', 'scenery.hollow-toppled-mushrooms']), x, z,
                scale=pr.uniform(0.8, 1.2))
    for k in range(4):
        x, z = around(DEN_POOL, pr.uniform(17, 22), k, 4, 0.4, pr)
        put(pr.choice(['scenery.substance-pool', 'scenery.substance-pool-small']), x, z, scale=pr.uniform(1.0, 1.4))

    # -- The ridge: the feral brood's ground, withered round its burrows, substance seeping.
    for k in range(30):
        a, d = pr.uniform(0, TAU), pr.uniform(14, 56)
        x, z = RIDGE[0] + d * math.cos(a), RIDGE[1] + 0.82 * d * math.sin(a)
        if ground.depth(x, z) == 0 and not ground.wet(x, z):
            put(pr.choice(WITHERED + ['scenery.hollow-bleached-mushrooms', 'stone-02', 'stone-04']), x, z,
                scale=pr.uniform(0.8, 1.2) if pr.random() < 0.7 else pr.uniform(1.8, 2.6))
    for k in range(5):
        x, z = around(RIDGE, pr.uniform(24, 40), k, 5, 0.5, pr)
        put(pr.choice(['scenery.substance-pool', 'scenery.substance-pool-small', 'scenery.substance-pool-large']), x, z,
            scale=pr.uniform(1.0, 1.4))
    put('scenery.hollow-ant-husk', RIDGE[0] - 30, RIDGE[1] + 34, scale=1.0, yaw=1.0)

    # -- The hornets' plateau: their great paper nest, the rest of a beetle they ate.
    put('scenery.giants-hornet-nest', HORNETS[0] - 6, HORNETS[1] - 10, scale=0.9, yaw=0.8)
    put('scenery.giants-beetle-husk', HORNETS[0] + 14, HORNETS[1] + 8, scale=0.7, yaw=2.1)

    # -- The north meadow: flowers in the sun round its amber, a great feather fallen in it.
    for at in ((MEADOW[0] - 30, MEADOW[1] - 6), (MEADOW[0] + 26, MEADOW[1] + 10), (MEADOW[0] - 6, MEADOW[1] - 30)):
        flower_bed(at, 10, 18, pr, ground)
    put('scenery.giants-feather', MEADOW[0] + 36, MEADOW[1] - 24, scale=0.8, yaw=0.4)

    # -- The bog: reeds, cattails and pads on the black water, old logs; the toads' pond.
    for k in range(14):
        a, d = pr.uniform(0, TAU), pr.uniform(2, 11)
        x, z = BOG_POND[0] + d * math.cos(a), BOG_POND[1] + 0.75 * d * math.sin(a)
        if ground.wet(x, z):
            put(pr.choice(PADS), x, z, scale=pr.uniform(1.6, 2.8), elevation=VALLEY_SURFACE + 0.03,
                heightMode='absolute', tint='#6f9c94')
    for k in range(10):
        x, z = around(BOG_POND, pr.uniform(13, 16), k, 10, 0.3, pr)
        put(pr.choice(['scenery.shore-cattails', 'scenery.woodland-reed-tuft']), x, z, scale=pr.uniform(0.9, 1.3))
    put('treetrunk-03', BOG_POND[0] - 16, BOG_POND[1] + 8, yaw=0.9, scale=3.4)

    # -- The stragglers' hollow: the empty snail shell they shelter by, their crate.
    put('scenery.giants-snail-shell', STRAYS[0] - 10, STRAYS[1] + 4, scale=1.0, yaw=2.4)
    for k in range(6):
        x, z = around(STRAYS, pr.uniform(12, 16), k, 6, 0.3, pr)
        put(pr.choice(FERNS), x, z, scale=pr.uniform(3, 4.4))

    # -- The sap spring: a rest under a fallen oak leaf, glowing flowers round it.
    put('scenery.giants-leaf-oak', SAP[0] - 10, SAP[1] + 6, scale=0.8, yaw=2.3)
    put('glow-flowers', SAP[0] + 5, SAP[1] - 4, scale=4.0)
    flower_bed((SAP[0] - 2, SAP[1] + 2), 9, 10, pr, ground, giants=False)

    # -- The mushroom circle: a fairy ring round the caplings, a red toadstool over it.
    put('scenery.glade-mushroom-ring', MUSHROOMS[0], MUSHROOMS[1], scale=2.2)
    for k in range(12):
        x, z = around(MUSHROOMS, 14, k, 12, 0.1, pr)
        if not on_way(x, z, 4):
            put(pr.choice(GLOW), x, z, scale=pr.uniform(6, 9))
    put('scenery.mega-mushroom', MUSHROOMS[0] - 18, MUSHROOMS[1] - 6, scale=1.0, yaw=0.4)

    # -- The crossroads: the Peddler's pitch, lanterns, waystones, pots and a cart's load.
    for s in (-1, 1):
        put('scenery.road.lantern-post', CROSSROADS[0] + s * 14, CROSSROADS[1] - 12, yaw=facing(CROSSROADS, (CROSSROADS[0] + s * 14, CROSSROADS[1] - 12)),
            scale=1.0, **with_effect({}, 'effect.environment.lantern-motes', x=-0.47, y=3.25, z=0))
    put('column-04', CROSSROADS[0] - 16, CROSSROADS[1] + 10, scale=3.0, yaw=0.4)
    for k, piece in enumerate(['pot-01', 'pot-02', 'pot-01-v0']):
        put(piece, CROSSROADS[0] + 10 + k * 2.6, CROSSROADS[1] + 9 + pr.uniform(-1, 1), scale=2.6)

    # -- The Rootbound pocket: the old roots awake round their amber.
    for k in range(5):
        x, z = around(ROOTBOUND, pr.uniform(20, 26), k, 5, 0.4, pr)
        put(pr.choice(['treeroot-01', 'treeroot-03', 'treeroot-05']), x, z, yaw=facing((x, z), ROOTBOUND),
            scale=pr.uniform(4, 5.5))
    put('scenery.giants-root', ROOTBOUND[0] + 22, ROOTBOUND[1] - 18, yaw=2.4, scale=0.8)
    glow_cluster((ROOTBOUND[0] - 18, ROOTBOUND[1] + 14), 4, 3, pr)

    # -- The stag's clearing: a fallen hollow log, moss boulders.
    put('scenery.woodland-hollow-log', STAG[0] + 8, STAG[1] - 9, yaw=1.2, scale=1.4)
    put('scenery.woodland-moss-boulder', STAG[0] - 10, STAG[1] + 7, scale=1.3)

    # -- The dew-spring nook: dew drops on the moss, ferns hiding the way.
    put('scenery.giants-dew-drops', NOOK[0] + 4, NOOK[1] + 3, scale=1.0)
    for k in range(5):
        x, z = around(NOOK, pr.uniform(9, 12), k, 5, 0.3, pr)
        put(pr.choice(FERNS), x, z, scale=pr.uniform(3, 4.2))

    # -- The west gate: Oleander's road comes out of the woods between old waystones.
    for s in (-1, 1):
        put('column-01', WEST_GATE[0] + 6, WEST_GATE[1] + s * 13, scale=3.2)
    put('scenery.founding.oleander-stills', MEET[0] - 14, MEET[1] - 12, yaw=0.0, scale=1.3)
    # -- The stands in the north lands: thickets of bushes, great ferns and boulders, caps.
    for (x0, z0), r, seed in STANDS:
        sr = random.Random(seed)
        for k in range(int(r * r * 0.12)):
            a, d = sr.uniform(0, TAU), (r - 2) * math.sqrt(sr.random())
            x, z = x0 + d * math.cos(a), z0 + d * math.sin(a)
            roll = sr.random()
            if roll < 0.35:
                put(sr.choice(['bush-01', 'bush-02', 'bush-03', 'bush-04', 'bush-05']), x, z, scale=sr.uniform(2.6, 4.0))
            elif roll < 0.6:
                put(sr.choice(['plant-03-01', 'plant-03-02', 'plant-05', 'plant-06', 'plant-08']), x, z,
                    scale=sr.uniform(4.0, 5.5))
            elif roll < 0.75:
                put(sr.choice(BIG_STONES), x, z, scale=sr.uniform(2.6, 4.4))
            elif roll < 0.85:
                glow_cluster((x, z), 2, 1.5, sr, (7, 10))
            else:
                put('tree-01', x, z, scale=sr.uniform(2.6, 3.6))

    # -- Beyond the north edge, the great beech trunks of the old wood stand over everything;
    #    an ancient tree in the far corners.
    for x, z, yaw, scale in ((96, -22, 0.4, 0.9), (262, -30, 2.0, 1.0), (430, -18, 4.1, 0.85)):
        put('scenery.giants-beech-trunk', x, z, yaw=yaw, scale=scale)
    for x, z in ((-6, 470), (486, 476), (486, 250)):
        put('scenery.canopy-ancient-tree', x, z, scale=pr.uniform(1.0, 1.3))
    stream_banks(ground)


def stream_banks(ground):
    """The stream's banks lively: stones half in the water, ferns, flowers, the odd glowing
    cap, lily pads in the slow reaches; the ford and the pool left to their own pieces."""
    br = random.Random(71)
    for line, width in ((smooth(RIVER_EAST, 4), 16), (smooth(RIVER_WEST, 4), 14)):
        for k in range(1, len(line) - 1):
            (ax, az), (bx, bz) = line[k - 1], line[k + 1]
            d = math.hypot(bx - ax, bz - az) or 1
            nx, nz = -(bz - az) / d, (bx - ax) / d
            x0, z0 = line[k]
            if math.hypot(x0 - FORD[0], z0 - FORD[1]) < 20 or math.hypot(x0 - POOL[0], z0 - POOL[1]) < 30 \
                    or x0 > SIZE - B + 4 or x0 < FALLS[0] + 8:
                continue
            for side in (-1, 1):
                if br.random() < 0.2:
                    continue
                ex, ez = x0 + side * nx * width / 2, z0 + side * nz * width / 2
                roll = br.random()
                if roll < 0.35:
                    o = br.uniform(-1.5, 1.0)
                    put(br.choice(BIG_STONES), ex + side * nx * o, ez + side * nz * o, scale=br.uniform(0.9, 1.8))
                if br.random() < 0.5:
                    o = br.uniform(-2.5, 1.5)
                    put(br.choice(SMALL_STONES), ex + side * nx * o + br.uniform(-1, 1), ez + side * nz * o,
                        scale=br.uniform(0.8, 1.5))
                if br.random() < 0.5:
                    o = br.uniform(1.5, 4.5)
                    put(br.choice(FERNS + FLOWERS), ex + side * nx * o, ez + side * nz * o, scale=br.uniform(2.8, 4.4))
                if br.random() < 0.08:
                    glow_cluster((ex + side * nx * 3, ez + side * nz * 3), 2, 1.5, br, (6, 8))
                if br.random() < 0.18:
                    o = br.uniform(1.5, width / 2 - 1)
                    px, pz = ex - side * nx * o, ez - side * nz * o
                    for j in range(br.randint(2, 4)):
                        put(br.choice(PADS), px + br.uniform(-2, 2), pz + br.uniform(-2, 2), scale=br.uniform(1.4, 2.4),
                            elevation=VALLEY_SURFACE + 0.03, heightMode='absolute', tint='#79a69a')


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
            if ground.depth(x, z) > 0 or ground.wet(x, z):
                continue
            if near_line(x, z, WAY_LINES, 3.0):
                continue
            wobble = 2.5 * math.sin(x * 0.11 + 1.7) * math.cos(z * 0.09 + 0.4) + 1.5 * math.sin((x + z) * 0.23)
            share, moss = painted(x, z)
            dither = _hash(gx, gz, 9)
            if share > 0.45:
                if moss > 0.4 and dither < 0.4:
                    cells[gz * span + gx] = 3
                continue
            if share > 0.25 and dither < (share - 0.25) / 0.2:
                continue
            cells[gz * span + gx] = 2 if ground.clear(x, z) < 6 + wobble else (3 if dither < 0.12 else 1)
    import base64
    c.call('edit', label='Founding: grass', commands=[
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
    objects = camera_safe(objects, ground)
    SCENERY[:] = camera_safe(SCENERY, ground)
    c.call('edit', label='Founding: places', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': objects + SCENERY}])
    c.call('save', force=True)
    grass(c)
    c.call('save', force=True)


MISSION = os.path.join(PACKAGE, 'mission.lua')


def snap(ground, p, need=2.5):
    """The nearest walkable point to p with `need` cells clear round it."""
    for r in range(0, 40):
        for k in range(max(1, r * 6)):
            a = k * TAU / max(1, r * 6)
            x, z = p[0] + r * 0.5 * math.cos(a), p[1] + r * 0.5 * math.sin(a)
            if ground.depth(x, z) == 0 and not ground.wet(x, z) and ground.clear(x, z) >= need:
                return [round(x), round(z)]
    raise SystemExit(f'nowhere to stand near {p}')


def cam(id_, focus, eye_at, distance, pitch, height=1.0, fov=36.0):
    """A saved camera looking at `focus` from the side `eye_at` lies on."""
    yaw = math.degrees(math.atan2(eye_at[0] - focus[0], eye_at[1] - focus[1])) % 360
    return {'id': id_, 'x': round(focus[0], 1), 'y': round(focus[1], 1), 'height': height, 'distance': distance,
            'pitch': pitch, 'yaw': round(yaw, 1), 'fov': fov}


FOOTPRINTS = {}


def footprint(definition):
    """A building's footprint (width, depth) in cells."""
    if definition not in FOOTPRINTS:
        import glob
        for f in glob.glob(os.path.join(ROOT, 'base', 'buildings', '**', '*.json'), recursive=True):
            d = json.load(open(f))
            if d.get('footprint'):
                FOOTPRINTS[d['id']] = (d['footprint']['width'], d['footprint']['depth'])
    return FOOTPRINTS.get(definition, (2, 2))


def lattice(p, size=(2, 2), rot=0.0):
    """A building's middle with its footprint's edges on the 2-cell building lattice (the
    lattice's phase follows the footprint's size)."""
    w, d = (size[1], size[0]) if round(rot) % 180 == 90 else size
    ox, oz = (w / 2 - 0.5) % 2, (d / 2 - 0.5) % 2
    return [math.floor((p[0] - ox) / 2) * 2 + ox, math.floor((p[1] - oz) / 2) * 2 + oz]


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


SET_PIECES = ('hornet-nest', 'beetle-husk', 'snail-shell', 'mega-mushroom', 'leaf-oak', 'founding.', 'beech-trunk',
              'ancient-tree', 'glade-mushroom-ring', 'giants-root', 'giants-feather')


def clear_round(c, spots, lines, bases):
    """Takes away any scenery whose blockers crowd a placed unit or building, a way, or a
    base's building ground."""
    reach = blockers()
    objects = c.call('read_document', document=SC)['value']['objects']
    kept = []
    for o in objects:
        r = reach.get(o['asset'])
        if r is not None and not any(k in o['asset'] for k in SET_PIECES):
            r *= o.get('scale', 1)
            if any(math.hypot(o['x'] - p['x'], o['z'] - p['y']) < r + 3 for p in spots):
                continue
            if near_line(o['x'], o['z'], lines, r + 3):
                continue
            if any(math.hypot(o['x'] - b[0], o['z'] - b[1]) < rr + r for b, rr in bases):
                continue
        kept.append(o)
    print('cleared', len(objects) - len(kept), 'blocking pieces round the units, ways and bases')
    c.call('edit', label='Founding: room round the units', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': kept}])


TALL_PIECES = ('stone-01', 'stone-02', 'stone-04', 'stone-05', 'stone-06', 'column', 'treetrunk', 'treeroot', 'tree-0',
               'giants-', 'mega-', 'glow-mushrooms-tall', 'plant-03', 'plant-05', 'plant-06', 'bush-', 'dandelion',
               'daisy', 'standard')


def clear_stage(c, spots, r=10, keep=('founding.standard',)):
    """Takes tall pieces away from where scenes stand their actors, so close shots see faces."""
    objects = c.call('read_document', document=SC)['value']['objects']
    kept = [o for o in objects if any(k in o['asset'] for k in keep) or not (
        any(k in o['asset'] for k in TALL_PIECES) and any(math.hypot(o['x'] - p[0], o['z'] - p[1]) < r for p in spots))]
    print('cleared', len(objects) - len(kept), "tall pieces from the scenes' marks")
    c.call('edit', label='Founding: room for the scenes', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': kept}])


def mission_section(c):
    ground = Ground(PACKAGE)
    s = lambda p, need=2.5: snap(ground, p, need)
    P = {}
    E = []

    def unit(id_, definition, at, owner='player.1', rot=None, **extra):
        e = {'id': id_, 'definition': definition, 'owner': owner, 'position': {'x': at[0], 'y': at[1]},
             'rotation': round(rot if rot is not None else drng.uniform(0, 360), 1)}
        e.update(extra)
        E.append(e)

    def building(id_, definition, at, owner='none', rot=0.0, **state):
        state.setdefault('construction', 'complete')
        unit(id_, definition, lattice(at, footprint(definition), rot), owner=owner, rot=rot, initialState=state)

    camps = []

    def camp(id_, members, home, aggro=5, leash=10, aggression='players', **extra):
        cp = {'id': id_, 'members': members, 'home': {'x': home[0], 'y': home[1]}, 'aggroRange': aggro,
              'leash': leash, 'aggression': aggression}
        cp.update(extra)
        camps.append(cp)

    # -- The colony: the Nest in the glade; the column coming up the south road.
    building('colony.nest', 'building.ants.fort', NEST, owner='player.1', inventory={'item.nectar': 350})
    road = smooth(ARRIVAL, 8)
    unit('queen', 'unit.ants.queen', s([250, 428]), rot=180)
    column = [('raider.1', 'warrior', -3, 434), ('raider.2', 'warrior', 3, 434), ('raider.3', 'warrior', -3, 439),
              ('raider.4', 'warrior', 3, 439), ('needler.1', 'archer', -3, 444), ('needler.2', 'archer', 3, 444)]
    for k, (id_, kind, dx, z) in enumerate(column):
        unit(id_, 'unit.ants.' + kind, s([250 + dx, z], 1.5), rot=180)
    for k in range(5):
        unit(f'worker.{k + 1}', 'unit.ants.settler', [247 + (k % 3) * 3, 446 + (k // 3) * 0], rot=180)
    # Where each goes in the opening: the warriors before the rise, the workers to the Nest.
    P['rise'] = s(RISE, 2.0)
    P['address'] = s([RISE[0] + 16, RISE[1] + 20])
    P['standard'] = [RISE[0], RISE[1]]
    for k, (id_, _, _, _) in enumerate(column):
        P[id_.replace('.', '_')] = s([RISE[0] + 12 + (k % 3) * 6, RISE[1] + 30 + (k // 3) * 6], 1.5)
    for k in range(5):
        P[f'worker_{k + 1}'] = s([NEST[0] - 16 + (k % 3) * 5, NEST[1] - 14 + (k // 3) * 22], 1.5)
    P['pan'] = s([251, 400])
    P['nest'] = [NEST[0], NEST[1]]
    P['spring'] = [SPRING[0], SPRING[1]]
    # Oleander and his porters on the west road; where they meet the Queen.
    unit('oleander', 'unit.ants.royal-alchemist', s(WEST_GATE, 1.5), owner='player.3', rot=90, activation='script')
    unit('porter.1', 'unit.ants.settler', s([WEST_GATE[0] - 4, WEST_GATE[1] - 4], 1.2), owner='player.3', rot=90,
         activation='script')
    unit('porter.2', 'unit.ants.settler', s([WEST_GATE[0] - 4, WEST_GATE[1] + 4], 1.2), owner='player.3', rot=90,
         activation='script')
    P['meet_oleander'] = s(MEET, 1.5)
    P['meet_queen'] = s([MEET[0] + 16, MEET[1]], 1.5)
    P['meet_porter_1'] = s([MEET[0] - 7, MEET[1] - 6], 1.2)
    P['meet_porter_2'] = s([MEET[0] - 8, MEET[1] + 6], 1.2)
    # The sleeping Alate in its flower bed; where it flies off to.
    unit('alate-sleeper', 'unit.ants.winglancer', s(ALATE, 1.5), owner='player.3', rot=120)
    P['alate_away'] = s([ALATE[0] - 28, ALATE[1] + 14])

    # -- The feral brood: the ridge's two burrows and spire, the den's burrow and spire,
    #    their guards; an outpost on the north meadow.
    feral = {'appearance': {'scale': 1.08}}
    building('burrow.ne.1', 'building.ants.barracks', [RIDGE[0] + 10, RIDGE[1] - 26], owner='player.2')
    building('burrow.ne.2', 'building.ants.barracks', [RIDGE[0] + 34, RIDGE[1] + 2], owner='player.2')
    building('spire.ne', 'building.ants.tower', [RIDGE[0] - 30, RIDGE[1] + 30], owner='player.2')
    building('spire.ne.2', 'building.ants.tower', [RIDGE[0] - 40, RIDGE[1] - 8], owner='player.2')
    for k, (dx, dz, kind) in enumerate(((-12, 4, 'warrior'), (-6, 10, 'warrior'), (6, -8, 'warrior'), (14, 0, 'warrior'),
                                        (0, 16, 'archer'), (22, -16, 'archer'), (4, 24, 'burster'), (-26, 20, 'warrior'),
                                        (-20, 26, 'warrior'), (18, 18, 'archer'))):
        unit(f'feral.{k + 1}', 'unit.ants.' + kind, s([RIDGE[0] + dx, RIDGE[1] + dz], 1.5), owner='player.2', **feral)
    building('burrow.nw', 'building.ants.barracks', [DEN[0] - 14, DEN[1] - 22], owner='player.2')
    building('spire.nw', 'building.ants.tower', [DEN[0] + 18, DEN[1] + 30], owner='player.2')
    for k, (dx, dz, kind) in enumerate(((0, 10, 'warrior'), (6, 4, 'warrior'), (-18, 8, 'warrior'), (-4, 18, 'archer'),
                                        (14, 22, 'warrior'), (10, -10, 'burster'))):
        unit(f'feral.{k + 11}', 'unit.ants.' + kind, s([DEN[0] + dx, DEN[1] + dz], 1.5), owner='player.2', **feral)
    for k, (dx, dz, kind) in enumerate(((-4, 0, 'warrior'), (4, 3, 'warrior'), (0, -5, 'archer'))):
        unit(f'feral.meadow.{k + 1}', 'unit.ants.' + kind, s([MEADOW[0] + 14 + dx, MEADOW[1] - 12 + dz], 1.5),
             owner='player.2', **feral)

    # -- Substance: the spring at the glade's door, and more out in the wilds.
    building('substance-spring', 'building.neutral.corrupted-root', SPRING)
    for id_, at in (('substance.bog', (BOG[0] + 14, BOG[1] - 14)), ('substance.roots', (ROOTBOUND[0] - 8, ROOTBOUND[1] - 18)),
                    ('substance.meadow', (MEADOW[0] - 22, MEADOW[1] + 14)), ('substance.den', (DEN[0] + 22, DEN[1] - 4)),
                    ('substance.ridge', (RIDGE[0] - 4, RIDGE[1] - 34)), ('substance.stag', (STAG[0] - 6, STAG[1] - 14))):
        building(id_, 'building.neutral.corrupted-root', s(at, 4))

    # -- Neutral places: the sap spring, the Peddler, caches and pods, the dew-spring nook.
    building('sap-spring', 'building.neutral.sap-spring', SAP)
    building('peddler', 'building.neutral.merchant', [CROSSROADS[0] + 2, CROSSROADS[1] - 4], wares=[
        {'item': 'item.resin-salve', 'price': [{'item': 'item.nectar', 'amount': 75}], 'stock': 3, 'restockTicks': 2400},
        {'item': 'item.moon-dew', 'price': [{'item': 'item.nectar', 'amount': 75}], 'stock': 2, 'restockTicks': 2400},
        {'item': 'item.trailkeeper-flask', 'price': [{'item': 'item.nectar', 'amount': 125}], 'stock': 2,
         'restockTicks': 3600},
        {'item': 'item.mossweave-wraps', 'price': [{'item': 'item.nectar', 'amount': 150}], 'stock': 1,
         'restockTicks': 7200},
        {'item': 'item.scout-whistle', 'price': [{'item': 'item.nectar', 'amount': 100}], 'stock': 1,
         'restockTicks': 4800},
        {'item': 'item.firefly-pendant', 'price': [{'item': 'item.nectar', 'amount': 175}], 'stock': 1,
         'restockTicks': 9600}])
    building('falls-cache', 'building.neutral.amber-cache', s(CACHE, 1.5),
             inventory={'item.quickstep-spurs': 1, 'item.restoration-draught': 1})
    rub = s([NOOK_WAY[2][0], NOOK_WAY[2][1]], 1.0)
    building('nook-rubble', 'building.neutral.rubble', [NOOK_WAY[1][0] + 4, NOOK_WAY[1][1] + 3], rot=90.0)
    building('nook-rubble.2', 'building.neutral.rubble', rub, rot=90.0)
    building('nook-spring', 'building.neutral.dew-spring', [NOOK[0] + 2, NOOK[1] + 2])
    unit('nook-dew', 'item.moon-dew', s([NOOK[0] - 6, NOOK[1] - 3], 1.0), owner='none', rot=0)
    building('road-cache', 'building.neutral.amber-cache', s([236, 420], 2), inventory={'item.resin-salve': 1})
    for id_, at in (('road-pod.1', (266, 418)), ('road-pod.2', (232, 440)), ('roots-pod', (ROOTBOUND[0] + 14, ROOTBOUND[1] + 6)),
                    ('hollow-pod', (SAP[0] - 8, SAP[1] - 6)), ('meadow-pod', (MEADOW[0] + 30, MEADOW[1] + 18))):
        building(id_, 'building.neutral.seed-pod', s(at, 2))
    building('den-crate', 'building.neutral.supply-crate', s([DEN[0] - 26, DEN[1] - 6], 2),
             inventory={'item.trailkeeper-flask': 1})

    # -- The Hollow's stragglers, kneeling by their snail shell.
    st = s(STRAYS, 2)
    unit('stray.1', 'unit.ants.warrior', s([st[0] - 4, st[1] - 3], 1.5), owner='player.4', rot=45)
    unit('stray.2', 'unit.ants.warrior', s([st[0] + 5, st[1] - 1], 1.5), owner='player.4', rot=160)
    unit('stray.3', 'unit.ants.archer', s([st[0] + 1, st[1] + 5], 1.5), owner='player.4', rot=290)
    building('strays-crate', 'building.neutral.supply-crate', s([st[0] + 12, st[1] - 6], 2),
             inventory={'item.resin-salve': 1})

    # -- Camps, each at the end of its way, two or three at most.
    m = s(MUSHROOMS)
    unit('mushrooms.1', 'unit.neutral.capling', s([m[0] - 5, m[1] - 2]), owner='none')
    unit('mushrooms.2', 'unit.neutral.capling', s([m[0] + 5, m[1] - 2]), owner='none')
    unit('mushrooms.3', 'unit.neutral.puffcap', s([m[0], m[1] + 5]), owner='none')
    camp('mushrooms', ['mushrooms.1', 'mushrooms.2', 'mushrooms.3'], m, aggro=4, leash=8, fixedDrops=['item.resin-salve'])
    b = s([BOG_POND[0] - 2, BOG_POND[1] - 15])   # on the pond's north shore, off the way through the gully
    unit('bog-toads.1', 'unit.neutral.young-toad', s([b[0] - 4, b[1] - 3]), owner='none')
    unit('bog-toads.2', 'unit.neutral.tree-frog', s([b[0] + 4, b[1] + 1]), owner='none')
    unit('bog-toads.3', 'unit.neutral.tadpole-spirit', s([b[0], b[1] + 6]), owner='none')
    camp('bog-toads', ['bog-toads.1', 'bog-toads.2', 'bog-toads.3'], b, lootPool='loot.camp.medium')
    rt = s([ROOTBOUND[0] - 8, ROOTBOUND[1] + 6])
    unit('rootbound.1', 'unit.neutral.rootling', s([rt[0] - 5, rt[1]]), owner='none')
    unit('rootbound.2', 'unit.neutral.old-root', s([rt[0] + 5, rt[1] - 2]), owner='none')
    camp('rootbound', ['rootbound.1', 'rootbound.2'], rt, lootPool='loot.camp.medium')
    hn = s(HORNETS)
    unit('hornets.1', 'unit.neutral.hornet-guard', s([hn[0] - 6, hn[1] + 5]), owner='none')
    unit('hornets.2', 'unit.neutral.hornet-guard', s([hn[0] + 6, hn[1] + 5]), owner='none')
    unit('hornets.3', 'unit.neutral.nest-mother', s([hn[0], hn[1] - 4]), owner='none')
    camp('hornets', ['hornets.1', 'hornets.2', 'hornets.3'], hn, aggro=6, leash=9, fixedDrops=['item.warcaller-standard'])
    sg = s(STAG, 3)
    unit('stag', 'unit.neutral.hollow-stag', sg, owner='none', rot=200)
    camp('stag', ['stag'], sg, aggro=5, leash=10, fixedDrops=['item.ancient-heartwood'])
    sp = s([MEADOW[0] - 18, MEADOW[1] + 8])
    unit('sporelings.1', 'unit.neutral.violet-sporeling', s([sp[0] - 3, sp[1]]), owner='none')
    unit('sporelings.2', 'unit.neutral.violet-sporeling', s([sp[0] + 3, sp[1] + 3]), owner='none')
    camp('sporelings', ['sporelings.1', 'sporelings.2'], sp, lootPool='loot.camp.easy')
    ck = s(CACHE, 1.5)
    unit('falls-wisp', 'unit.neutral.willow-wisp', s([ck[0] + 8, ck[1]], 1.2), owner='none')
    camp('falls-wisp', ['falls-wisp'], [ck[0] + 8, ck[1]], aggro=2, leash=6, aggression='passive',
         lootPool='loot.camp.medium')
    nk = s([NOOK[0] - 4, NOOK[1] + 4], 1.5)
    unit('dew.1', 'unit.neutral.dew-sprite', nk, owner='none')
    unit('dew.2', 'unit.neutral.dew-sprite', s([nk[0] + 4, nk[1] - 3], 1.2), owner='none')
    camp('dew', ['dew.1', 'dew.2'], nk, aggro=3, leash=6, lootPool='loot.camp.easy')

    ways = WAY_LINES + [smooth([list(MOUTH_W), [MOUTH_W[0], 290]]), smooth([list(MOUTH_E), [MOUTH_E[0], 290]])]
    bases = [(b, 58 if k == 'glade' else 20) for k, b in BASES.items()]
    clear_round(c, [e['position'] for e in E], ways, bases)
    clear_stage(c, [P[k] for k in ('rise', 'address', 'raider_1', 'meet_oleander', 'meet_queen')], 10)

    R = lambda id_, at, r: {'id': id_, 'x': round(at[0]), 'y': round(at[1]), 'radius': r}
    regions = [R('rise', RISE, 7), R('glade', GLADE, 62), R('sap', SAP, 16), R('merchant', CROSSROADS, 20),
               R('bog', BOG, 26), R('roots', ROOTBOUND, 24), R('hornets', HORNETS, 30), R('falls', CACHE, 10),
               R('bridge', [108, 210], 16), R('ridge', RIDGE, 46), R('den', DEN, 40), R('spring', SPRING, 16),
               R('nook', NOOK, 14), R('mushrooms', MUSHROOMS, 16), R('alate-near', ALATE, 16), R('west', WEST_GATE, 10),
               R('meet', MEET, 8), R('front', s([252, 272], 4), 10), R('strays', st, 18)]
    cameras = [
        cam('arrival', [251, 422], [252, 372], 62, 13, height=3, fov=24),
        cam('glade-mouth', [RISE[0] - 6, RISE[1] - 2], [RISE[0] + 50, RISE[1] + 30], 72, 26, height=2),
        cam('glade-wide', NEST, [NEST[0] + 60, NEST[1] + 110], 130, 34, height=0, fov=40),
        cam('west-road', [WEST_GATE[0] + 14, WEST_GATE[1]], [WEST_GATE[0] + 60, WEST_GATE[1] + 8], 52, 20, height=4,
            fov=30),
        cam('spring', SPRING, [SPRING[0] - 26, SPRING[1] + 30], 40, 22),
        cam('victory', NEST, [NEST[0] + 20, NEST[1] + 100], 104, 42, height=0, fov=40),
    ]
    old = c.call('read_document', document=D)['value']['mission']
    section = {'objectives': old['objectives'], 'players': old['players'], 'regions': regions, 'cameras': cameras}
    base_list = [{'id': f'base.{k}', 'kind': 'expansion', 'x': b[0], 'z': b[1], 'turn': 'n',
                  'fruit': 'building.neutral.physalis', 'decal': {'set': 'bases', 'piece': 'pad'}}
                 for k, b in BASES.items()]
    c.call('edit', label='Founding: units, camps and the mission', commands=[
        {'op': 'set', 'document': D, 'pointer': '/entities', 'value': E},
        {'op': 'set', 'document': D, 'pointer': '/camps', 'value': camps},
        {'op': 'set', 'document': D, 'pointer': '/bases', 'value': base_list},
        {'op': 'set', 'document': D, 'pointer': '/mission', 'value': section},
        {'op': 'set', 'document': D, 'pointer': '/landscape', 'value': {'environment': {
            'hour': 9.0, 'playing': False, 'weather': {'kind': 'clear'}, 'atmosphere': 'atmosphere.enchanted-forest-morning'}}},
    ])
    c.call('save', force=True)
    lua = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'founding.lua')).read()
    points = '\n'.join(f'  {k} = {{ {v[0]}, {v[1]} }},' for k, v in sorted(P.items()))
    lua = lua.replace('-- POINTS --', points)
    fx = {k: effect(f'effect.scene.founding.{k.replace("_", "-")}') for k in ('standard_planted', 'alate_sneeze',
                                                                             'siphon_drawn')}
    lua = lua.replace('-- FX --', '\n'.join(f'  {k} = "{v}",' for k, v in fx.items() if v))
    open(MISSION, 'w').write(lua)
    print('mission written:', len(E), 'entities,', len(camps), 'camps,', len(regions), 'regions')


def picture(c, out):
    c.picture(M, out, scale=2)
    print('picture', out)


if __name__ == '__main__':
    c = mcp.Client()
    if '--fresh' in sys.argv:
        c.call('edit', label='Founding: playable area, a morning glade', commands=[
            {'op': 'set', 'document': D, 'pointer': '/bases', 'value': []},
            {'op': 'set', 'document': D, 'pointer': '/entities', 'value': []},
            {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
            {'op': 'set', 'document': D, 'pointer': '/playable',
             'value': {'x': B, 'z': B, 'width': SIZE - 2 * B, 'height': SIZE - 2 * B}},
        ])
    if '--dress' not in sys.argv and '--mission' not in sys.argv:
        terrain(c)
    out = os.environ.get('PICTURE', '/tmp/founding.png')
    picture(c, out)
    if '--terrain' in sys.argv:
        c.call('save', force=True)
        sys.exit(0)
    if '--mission' not in sys.argv:
        dress(c)
    if 'mission_section' in globals():
        mission_section(c)
    print(c.call('problems'))
