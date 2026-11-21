"""Authors The Glass Road (Act I, Mission Three) in the Enchanted Forest (D194) through the
editor's MCP tools, so everything it makes is ordinary editable content: blocks, outlines,
rivers, ramps, paint, patches, scatter, placed scenery, units and the mission section.

A night map (544 cells, x east, z south, playable 32-512):
- the ants' forward camp in a wooded hollow in the south-west, the old tunnel's rubble at its
  north edge;
- the Glass Road from the west edge across the middle of the map: the west outpost, the toll
  house, an old stone causeway over the dark river, the east outpost at the foot of the main
  ramp, the forecourt terrace, and the gated ramp up onto the station's plateau in the
  north-east, where the condenser stands behind the beetles' palisades;
- the river from the north edge down the map's middle into a lake in the south-east, the
  Hollow Stag's knoll in its far shallows;
- off the road: the north-west woods (the sap spring, the surveyor's glade behind a gap, an
  old ant shrine, the hornets' ledge, the meadow), the glass graveyard on the river's west
  bank, the bog south of the road, the briar east of the ramp, the east bank's field.

Run with your own server up (`CANOPY_MCP_PORT=7475 ./target/release/canopy mcp --data "$PWD"`,
the same variable for this client): `CANOPY_MCP_PORT=7475 python3 tools/maps/glass_road.py`.
`--terrain` stops after the ground and saves a picture (PICTURE); `--dress` redresses on the
saved ground; `--mission` writes only the mission."""
import json, math, os, random, sys, time, zlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'glass-road'
SIZE = 544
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
# The places. Levels: the lands 2 (6 m), the river valley and the south-east lowland 1, the
# forecourt terrace and the hornets' ledge 3, the station's plateau 4.

LANDS = 2
SURFACE = 2.66                  # the river's and the lake's water (level 1's ground at 3 m)
CAMP = (112, 440)
NEST = (110.5, 446.5)
RUBBLE = (80, 392)              # the old tunnel's rubble at the camp's north-west edge
TUNNEL_IN = (64, 380)
TUNNEL_OUT = (350, 148)         # a hollow under the station's west cliff, a way round to the forecourt
ROAD = [[14, 334], [60, 336], [110, 340], [160, 338], [200, 346], [236, 348], [262, 336], [292, 332], [322, 330],
        [352, 322], [378, 306], [396, 290]]
UPROAD = [[396, 290], [400, 272], [412, 244], [434, 220], [444, 206]]   # the main ramp, the terrace, the gate
OUTPOST_W = (170, 340)
TOLL = (226, 370)
CAUSEWAY = [[256, 336], [276, 334], [292, 332], [308, 331], [328, 329]]
OUTPOST_E = (396, 300)
TERRACE = (412, 230)
GATE = (444, 190)               # the plateau's south edge where the gated ramp comes down
STATION = (444, 110)
CONDENSER = (430, 76)
RIVER_N = [[300, -14], [296, 40], [310, 110], [300, 170], [290, 230], [290, 290], [292, 318]]
RIVER_S = [[292, 348], [296, 380], [312, 410], [340, 436], [374, 458]]
VALLEY = [[300, -12], [296, 40], [310, 110], [300, 170], [290, 230], [290, 290], [292, 332], [296, 380], [312, 410],
          [340, 436], [370, 456]]
VALLEY_W = [50, 48, 50, 48, 50, 52, 52, 52, 50, 50, 56]
LOWLAND = (432, 470)
LAKE = (432, 478)
SHALLOWS = (470, 468)
KNOLL = (470, 476)
GRAVEYARD = (270, 262)          # beetle glass broken on the river's west bank, down in the valley
WEST_FIELD = (70, 262)
SAP = (108, 168)
GLADE = (74, 84)                # the surveyor's glade, behind a gap in the ferns
SHRINE = (150, 54)
HORNETS = (196, 92)
MEADOW = (176, 212)
MEADOW_POND = (154, 202)
BOG = (214, 440)
BOG_POND = (206, 452)
EAST_FIELD = (362, 384)
BRIAR = (474, 318)

WAYS = [
    ROAD,
    [[112, 396], [114, 362], [110, 340]],                       # the camp up to the road
    [[150, 446], [184, 442], list(BOG)],                        # the camp to the bog
    [[228, 350], list(TOLL)],                                   # the toll house
    [[66, 336], [70, 300], list(WEST_FIELD)],                   # the west field
    [list(WEST_FIELD), [88, 220], list(SAP)],                   # the sap spring
    [list(SAP), [146, 190], list(MEADOW)],                      # the meadow
    [list(MEADOW), [192, 160], [196, 126]],                     # the hornets' ramp
    [list(MEADOW), [150, 150], [150, 96], list(SHRINE)],        # the old shrine
    [[246, 340], [256, 312], [262, 292]],                       # down to the glass graveyard
    [[322, 330], [342, 356], list(EAST_FIELD)],                 # the east bank's field
    [list(EAST_FIELD), [372, 404], [380, 416]],                 # down to the lowland
    [[392, 296], [436, 306], list(BRIAR)],                      # the briar
    [list(TUNNEL_OUT), [344, 186], [340, 222]],                 # the tunnel's hollow round to the forecourt
]
GLADE_WAY = [list(SAP), [96, 132], [84, 104], list(GLADE)]     # narrow, through the ferns
TUNNEL_WAY = [[96, 398], list(RUBBLE), [70, 384]]              # behind the rubble
STANDS = (((236, 200), 18, 41), ((360, 210), 14, 42), ((130, 270), 16, 43), ((250, 400), 14, 44),
          ((420, 380), 16, 45))


def terrain(c):
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)

    if call('map_outlines', op='list')['outlines']:
        raise SystemExit('The map has outlines: rebuild from a fresh server with the terrain files removed.')
    call('map_blocks', op='flat')
    whole = dict(**{'from': [-15.9, -15.9]}, to=[SIZE + 15.9, SIZE + 15.9])
    call('map_blocks', op='level', level=LANDS, **whole)
    call('map_blocks', op='paint', kind='wall', **whole)
    # Open ground: the camp, the road and the ways, and their clearings.
    call('map_blocks', op='paint', points=blob(*CAMP, 64, n=24, squash=0.85, seed=1, wobble=0.1), fill=True,
         kind='ground')
    call('map_blocks', op='paint', points=smooth(ROAD), radius=13, kind='ground')
    for way in WAYS[1:]:
        call('map_blocks', op='paint', points=smooth(way), radius=9, kind='ground')
    call('map_blocks', op='paint', points=smooth(GLADE_WAY), radius=4.5, kind='ground')
    call('map_blocks', op='paint', points=smooth(TUNNEL_WAY), radius=5, kind='ground')
    for (x, z), r, seed in ((OUTPOST_W, 26, 2), (TOLL, 18, 3), (OUTPOST_E, 28, 4), (WEST_FIELD, 30, 5), (SAP, 16, 6),
                            (GLADE, 20, 7), (SHRINE, 18, 8), (MEADOW, 38, 9), (BOG, 32, 10), (EAST_FIELD, 32, 11),
                            (BRIAR, 30, 12), ((70, 382), 10, 13), ((196, 126), 18, 14), ((262, 300), 14, 15),
                            (TUNNEL_OUT, 16, 16), ((338, 222), 12, 17)):
        call('map_blocks', op='paint', points=blob(x, z, r, n=16, seed=seed, wobble=0.12), fill=True, kind='ground')
    for (x, z), r, seed in STANDS:
        call('map_blocks', op='paint', points=blob(x, z, r, n=14, seed=seed, wobble=0.18), fill=True, kind='wall')

    def outline(points, level, kind='ground', **kw):
        return call('map_outlines', op='create', points=points, level=level, kind=kind, **kw)['id']

    valley = outline(band(VALLEY, VALLEY_W, every=2), 1)
    lowland = outline(blob(*LOWLAND, 92, n=26, squash=0.6, seed=21, wobble=0.1), 1)
    hornets = outline(blob(*HORNETS, 26, n=18, squash=0.9, seed=22, wobble=0.12), 3)
    terrace = outline(blob(*TERRACE, 60, n=22, squash=0.88, seed=23, wobble=0.06), 3)
    # The plateau's south face is straight where the gated ramp comes down, so the ramp falls
    # due south between straight cliffs and the gate's leaves close it.
    rim = blob(*STATION, 82, n=28, squash=0.94, seed=24, wobble=0.07)
    face = [k for k, (x, z) in enumerate(rim) if GATE[0] - 30 < x < GATE[0] + 30 and z > GATE[1] - 22]
    rim = rim[:face[0]] + [[GATE[0] + 24, GATE[1]], [GATE[0] - 24, GATE[1]]] + rim[face[-1] + 1:]
    plateau = outline(rim, 4, sharp=[face[0], face[0] + 1])
    outline(band(CAUSEWAY, [26, 26, 26, 26, 26]), LANDS)

    shapes = {o['id']: o['points'] for o in call('map_outlines', op='list')['outlines']}
    ramps = [
        (dict(id=terrace, width=28, length=12), (398, 282)),
        (dict(id=terrace, width=14, length=10), (352, 222)),
        (dict(id=plateau, width=30, length=12), GATE),
        (dict(id=hornets, width=16, length=10), (196, 118)),
        (dict(id=valley, direction='in', width=16, length=10), (264, 288)),
        (dict(id=lowland, direction='in', width=22, length=10), (382, 418)),
    ]
    for kw, target in ramps:
        share = share_at(shapes[kw['id']], target)
        done = False
        for edges in (('straight',) if kw['id'] == plateau else ('natural', 'straight')):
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

    # The water: the dark river in two reaches round the causeway, the lake, its shallows and
    # the knoll; the meadow's and the bog's ponds.
    for line in (RIVER_N, RIVER_S):
        call('map_rivers', op='create', points=line, width=[17] * len(line), depth=[1.3] * len(line),
             surface=[SURFACE] * len(line))
    outline(blob(*LAKE, 66, n=24, squash=0.56, seed=31, wobble=0.12), 1, 'water', surface=SURFACE, depth=1.4)
    outline(blob(*SHALLOWS, 26, n=18, squash=0.8, seed=32, wobble=0.15), 1, 'water', surface=SURFACE, depth=0.35)
    outline(blob(*KNOLL, 13, n=14, squash=0.85, seed=33, wobble=0.12), 1)
    outline(blob(*MEADOW_POND, 13, n=14, squash=0.75, seed=34, wobble=0.15), LANDS, 'water', surface=5.66, depth=0.7)
    outline(blob(*BOG_POND, 15, n=16, squash=0.7, seed=35, wobble=0.18), LANDS, 'water', surface=5.66, depth=0.6)
    call('map_hills', op='create', points=blob(*KNOLL, 11, n=12, squash=0.85, seed=36, wobble=0.1), height=1.8,
         falloff=6)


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


WAY_LINES = [smooth(w) for w in WAYS] + [smooth(UPROAD), smooth(GLADE_WAY), smooth(TUNNEL_WAY)]
BASES = {
    'camp': NEST,
    'west-field': (70.5, 258.5),
    'meadow': (188.5, 222.5),
    'east-field': (366.5, 386.5),
    'briar': (478.5, 316.5),
}
PLACES = [CAMP, RUBBLE, OUTPOST_W, TOLL, OUTPOST_E, TERRACE, GATE, STATION, CONDENSER, GRAVEYARD, WEST_FIELD, SAP,
          GLADE, SHRINE, HORNETS, MEADOW, BOG, EAST_FIELD, BRIAR, KNOLL] + list(BASES.values())


def on_way(x, z, r):
    return near_line(x, z, WAY_LINES, r)


def in_base(x, z, extra=0.0):
    """Within a base's building ground (the camp keeps a wide ring)."""
    return any(math.hypot(x - a, z - b) < (52 if k == 'camp' else 22) + extra for k, (a, b) in BASES.items())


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




def cliffs_and_banks(c):
    """Ferns, rubble and roots along every cliff's foot and lip; reeds, ferns and stones along
    the river and the ponds."""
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
                     density=0.12, mode='foot', reach=5, seed=seed + 2)
    for line in (RIVER_N, RIVER_S):
        seed += 11
        call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=line, radius=22, density=0.55,
             mode='bank', reach=6, seed=seed)
        call('map_scatter', op='scatter', set='scatter.ancient-reeds', points=line, radius=18, density=0.8,
             mode='bank', reach=2, seed=seed + 1)
        call('map_scatter', op='scatter', set='scatter.ancient-rubble', points=line, radius=20, density=0.25,
             mode='bank', reach=3, seed=seed + 2)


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
            moss, litter = noise(x, z, 1, 120), noise(x, z, 3, 90)
            if ground.depth(x, z) >= 1:
                dab(LITTER, [(x, z)], pr.uniform(22, 32), 0.45 + 0.4 * litter, falloff=1.0, grain=0.2)
                if moss > 0.5:
                    dab(MOSS, [(x, z)], pr.uniform(18, 26), 0.45, falloff=1.0, grain=0.2)
                continue
            if ground.clear(x, z) < 10:
                dab(LITTER, [(x, z)], pr.uniform(12, 18), 0.25 + 0.4 * litter, falloff=1.0, grain=0.25)
            if moss > 0.45:
                dab(MOSS, [(x, z)], pr.uniform(18, 28), 0.3 + 1.4 * (moss - 0.45), falloff=1.0, grain=0.15)
    # The Glass Road: worn earth and sunk stones, stony where the beetles built; the side ways
    # trodden earth.
    road = smooth(ROAD + UPROAD[1:], 6)
    dab(EARTH, road, 7, 0.5, falloff=1.0, grain=0.3)
    dab(PEBBLES, road, 4.5, 0.75, falloff=0.7, grain=0.35)
    for line in WAY_LINES[1:]:
        dab(EARTH, line, 3, 0.55, falloff=0.8, grain=0.3)
    for at, r in ((OUTPOST_W, 18), (OUTPOST_E, 18), (TOLL, 12), (TERRACE, 34), (STATION, 52), (GRAVEYARD, 16)):
        dab(STONE, [at], r, 0.6, falloff=1.0, grain=0.45)
        dab(PAVING, [at], r * 0.5, 0.45, falloff=0.8, grain=0.5)
    dab(EARTH, [NEST], 22, 0.45, falloff=1.0, grain=0.35)
    for line in (RIVER_N, RIVER_S):
        dab(PEBBLES, line, 14, 0.5, falloff=1.0, grain=0.25)
    print('painted')


ROAD_LINE = smooth(ROAD + UPROAD[1:], 8)


def walk(line, step):
    """Points every `step` metres along a line, with the unit tangent there."""
    out, carry = [], 0.0
    for (ax, az), (bx, bz) in zip(line, line[1:]):
        d = math.hypot(bx - ax, bz - az)
        if d == 0:
            continue
        tx, tz = (bx - ax) / d, (bz - az) / d
        s = carry
        while s < d:
            out.append((ax + tx * s, az + tz * s, tx, tz))
            s += step
        carry = s - d
    return out


def palisade(points, pr, gaps=()):
    """A timber palisade along `points`: wall lengths, posts at the joints, a tower now and then;
    open where `gaps` (point, radius) say."""
    for k, (x, z, tx, tz) in enumerate(walk(smooth(points, 4), 7.0)):
        if any(math.hypot(x - g[0], z - g[1]) < r for g, r in gaps):
            continue
        yaw = math.atan2(tx, tz)
        put('scenery.glass-road-palisade-wall', x, z, yaw=yaw, scale=1.0)
        if k % 2 == 0:
            put('scenery.glass-road-palisade-post', x, z, yaw=yaw, scale=1.0)
        if k % 7 == 3:
            put('scenery.glass-road-palisade-tower', x - tz * 3, z + tx * 3, yaw=yaw, scale=1.0)


HUMS = [0]


def machine(at, pr, big=True, arcs=False):
    """A beetle glass vessel (every second one humming with its light: the effect lights are few),
    a coil crackling (its horns along x, as the arcs run), stones round them."""
    tank = 'scenery.glass-road-tank' if big else 'scenery.glass-road-tank-small'
    HUMS[0] += 1
    extra = with_effect({}, 'effect.environment.glass-hum') if HUMS[0] % 2 else {}
    put(tank, at[0], at[1], yaw=pr.uniform(0, TAU), scale=1.0, **extra)
    if arcs:
        put('scenery.glass-road.coil-tower', at[0] + 7, at[1] - 3, yaw=0.0, scale=1.0,
            **with_effect({}, 'effect.environment.arc-crackle', x=0, y=6.0, z=0))
    put('scenery.glass-road-fieldstones-small', at[0] - 4, at[1] + 4, yaw=pr.uniform(0, TAU), scale=1.0)


def pylon(x, z, toward, beacon=False):
    """A beetle lamp pylon, its orb (on the model's -x side) hanging out towards `toward`; with
    the beacon, its own light gives way to the beacon's."""
    vx, vz = toward[0] - x, toward[1] - z
    extra = with_effect({}, 'effect.environment.beacon', x=-1.25, y=5.2, z=0.78) if beacon else {}
    if extra:
        extra['light'] = {'intensity': 0.0}
    put('scenery.glass-road.lamp-pylon', x, z, yaw=math.atan2(vz, -vx), scale=1.0, **extra)


def places(c, ground):
    """The set pieces, place by place."""
    pr = random.Random(91)

    # -- The camp: the ants' amber lanterns round the Nest, a waystone, glow caps; the rubble's
    #    hollow at its north-west edge, ferns hiding it.
    for k in range(8):
        x, z = polar(*CAMP, 56, 20 + k * 40)
        z = CAMP[1] + (z - CAMP[1]) * 0.85
        if ground.depth(x, z) == 0 and not on_way(x, z, 5):
            put('scenery.road.lantern-post', x, z, yaw=facing((x, z), CAMP), scale=1.0,
                **with_effect({}, 'effect.environment.lantern-motes', x=-0.47, y=3.25, z=0))
    put('column-01', CAMP[0] + 20, CAMP[1] - 46, scale=3.0, yaw=0.4)
    for at in ((CAMP[0] - 44, CAMP[1] + 10), (CAMP[0] + 46, CAMP[1] + 18), (CAMP[0] - 20, CAMP[1] + 44)):
        glow_cluster(at, 4, 3, pr)
    for k in range(8):
        put(pr.choice(['plant-03-01', 'plant-03-02', 'plant-05', 'plant-06']), RUBBLE[0] + pr.uniform(-10, 4),
            RUBBLE[1] + pr.uniform(-8, 6), scale=pr.uniform(3.6, 4.8))
    put('scenery.hollow-collapsed-mound', TUNNEL_IN[0] - 4, TUNNEL_IN[1] - 6, scale=0.5, yaw=1.0)

    # -- The Glass Road: the beetles' lamps either side all the way, a tall pylon at the bends,
    #    heaps of fieldstones along the verges, stony ground where it turns.
    for k, (x, z, tx, tz) in enumerate(walk(ROAD_LINE, 26.0)):
        if x < B + 4 or any(math.hypot(x - p[0], z - p[1]) < 16 for p in (OUTPOST_W, OUTPOST_E, TOLL)):
            continue
        if near_line(x, z, [smooth(CAUSEWAY)], 14):
            continue
        s = 1 if k % 2 else -1
        lx, lz = x - tz * 9 * s, z + tx * 9 * s
        if ground.depth(lx, lz) == 0 and not ground.wet(lx, lz):
            put('scenery.glass-road-lantern', lx, lz, yaw=math.atan2(tx, tz), scale=1.0)
        if k % 3 == 0:
            px, pz = x + tz * 10 * s, z - tx * 10 * s
            if ground.depth(px, pz) == 0 and not ground.wet(px, pz):
                pylon(px, pz, (x, z), beacon=k % 9 == 0)
        if pr.random() < 0.5:
            fx, fz = x + tz * 12 * s, z - tx * 12 * s
            if ground.depth(fx, fz) == 0 and not ground.wet(fx, fz):
                put(pr.choice(['scenery.glass-road-fieldstones', 'scenery.glass-road-fieldstones-small']), fx, fz,
                    yaw=pr.uniform(0, TAU), scale=1.0)

    # -- The west outpost: two watchtowers either side of the road inside a palisade, a tank
    #    humming, a coil.
    palisade([[OUTPOST_W[0] - 20, OUTPOST_W[1] - 24], [OUTPOST_W[0] + 18, OUTPOST_W[1] - 26]], pr)
    palisade([[OUTPOST_W[0] - 20, OUTPOST_W[1] + 26], [OUTPOST_W[0] + 18, OUTPOST_W[1] + 26]], pr)
    machine((OUTPOST_W[0] + 14, OUTPOST_W[1] + 16), pr, big=False, arcs=True)

    # -- The toll house: the old beetle toll, the trader's wares, the engineer asleep by it.
    put('scenery.glass-road.toll-house', TOLL[0] + 8, TOLL[1] + 6, yaw=0.0, scale=1.0)
    put('pot-01', TOLL[0] - 8, TOLL[1] + 2, scale=2.6)
    put('pot-02', TOLL[0] - 10, TOLL[1] + 5, scale=2.4)
    put('scenery.glass-road-lantern', TOLL[0] - 2, TOLL[1] - 10, yaw=0.0, scale=1.0)

    # -- The causeway: old stone arches on both sides over the dark water, pylons at its ends,
    #    mist breathing off the river.
    # Two arches end to end each side over the river (its course crosses the causeway at x
    # about 292), the near ones facing the camera, the far ones turned round; their piers on
    # the river's bed and banks.
    mid = CAUSEWAY[2]
    for s, yaw in ((1, 0.0), (-1, math.pi)):
        for dx in (-7, 7):
            put('scenery.glass-road.causeway-arch', mid[0] + dx, mid[1] + s * 14.5, yaw=yaw, scale=1.0,
                elevation=2.2, heightMode='absolute')
    for end in (CAUSEWAY[0], CAUSEWAY[-1]):
        for s in (-1, 1):
            pylon(end[0], end[1] + s * 11, (end[0], end[1]), beacon=s == 1)
    for k, (x, z, tx, tz) in enumerate(walk(smooth(RIVER_N + RIVER_S, 3), 34.0)):
        if ground.wet(x, z) and abs(z - 332) > 20:
            put('lily-pad-a', x, z, scale=0.6, elevation=SURFACE + 0.02, heightMode='absolute', tint='#2c3f45',
                **with_effect({}, 'effect.environment.river-mist'))

    # -- The glass graveyard: down on the west bank, broken beetle tanks leaking, violet mist,
    #    carts smashed; violet caps grown out of it.
    for k in range(6):
        x, z = around(GRAVEYARD, pr.uniform(5, 13), k, 6, 0.4, pr)
        if not ground.wet(x, z):
            put(pr.choice(['scenery.glass-road-tank', 'scenery.glass-road-tank-small']), x, z, yaw=pr.uniform(0, TAU),
                scale=pr.uniform(0.9, 1.1), pitch=round(pr.uniform(-0.6, 0.6), 3), roll=round(pr.uniform(0.6, 1.3), 3),
                elevation=-0.4)
    put('scenery.glass-road.cart-wreck', GRAVEYARD[0] - 8, GRAVEYARD[1] + 6, yaw=0.7, scale=1.0)
    for k in range(4):
        x, z = around(GRAVEYARD, pr.uniform(8, 14), k + 0.5, 4, 0.4, pr)
        if not ground.wet(x, z):
            put(pr.choice(['scenery.substance-pool', 'scenery.substance-pool-small']), x, z, scale=pr.uniform(1.0, 1.3))
    put('scenery.substance-pool-small', GRAVEYARD[0] + 2, GRAVEYARD[1] - 2, scale=1.2,
        **with_effect({}, 'effect.environment.substance-mist'))
    glow_cluster((GRAVEYARD[0] - 12, GRAVEYARD[1] - 6), 4, 2.5, pr, tint=SICKLY)

    # -- The east outpost at the main ramp's foot: watchtowers in a palisade, tanks, a coil.
    # Along the road either side (it climbs north-east here), never across it.
    (ax, az), (bx, bz) = ROAD[-2], ROAD[-1]
    d = math.hypot(bx - ax, bz - az)
    tx, tz = (bx - ax) / d, (bz - az) / d
    mid = ((ax + bx) / 2, (az + bz) / 2)
    for side in (-1, 1):
        ox, oz = -tz * 30 * side, tx * 30 * side
        palisade([[mid[0] + ox - tx * 18, mid[1] + oz - tz * 18], [mid[0] + ox + tx * 14, mid[1] + oz + tz * 14]], pr)
    machine((OUTPOST_E[0] - 18, OUTPOST_E[1] + 12), pr, arcs=True)

    # -- The forecourt terrace: the beetles' yard before the gate: lamps, tanks, coils, mist.
    for at in ((TERRACE[0] - 30, TERRACE[1] + 4), (TERRACE[0] + 34, TERRACE[1] + 2)):
        machine(at, pr, arcs=True)
    put('scenery.glass-road-stony-ground', TERRACE[0] + 6, TERRACE[1] - 6, yaw=0.3, scale=1.4)
    put('scenery.substance-pool-small', TERRACE[0] - 10, TERRACE[1] + 22, scale=1.0,
        **with_effect({}, 'effect.environment.substance-mist'))

    # -- The station: its palisade along the plateau's lip either side of the gate and down its
    #    west side (the field outside it where the old tunnel comes up), the distillery towering
    #    over the condenser, tanks and coils and pipes, violet mist in the yard.
    palisade([[GATE[0] - 60, GATE[1] - 12], [GATE[0] - 18, GATE[1] - 4]], pr)
    palisade([[GATE[0] + 18, GATE[1] - 4], [GATE[0] + 62, GATE[1] - 14]], pr)
    palisade([[400, 54], [396, 100], [398, 150], [404, 172]], pr, gaps=(((398, 126), 6),))
    put('scenery.glass-road-condenser', CONDENSER[0], CONDENSER[1], yaw=0.0, scale=1.2)
    put('scenery.glass-road.distillery', CONDENSER[0] + 18, CONDENSER[1] - 16, yaw=0.0, scale=1.0,
        **with_effect({}, 'effect.environment.beacon', x=0, y=16.0, z=0))
    for at in ((CONDENSER[0] - 14, CONDENSER[1] + 6), (CONDENSER[0] + 30, CONDENSER[1] + 18), (500, 150), (398, 150)):
        machine(at, pr, big=pr.random() < 0.6, arcs=pr.random() < 0.6)
    for at in ((CONDENSER[0] + 6, CONDENSER[1] + 18), (452, 120)):
        put('scenery.substance-pool-small', at[0], at[1], scale=1.0, **with_effect({}, 'effect.environment.substance-mist'))
    for k in range(6):
        put('scenery.beetle-pipe-run', CONDENSER[0] - 4 + k * 8, CONDENSER[1] + 10, yaw=1.57, scale=1.0)
    # The yard: stony ground, rows of glass by the wells, pipes running from the wells to the
    # condenser, lamps along its lanes, an inner palisade round the Bastion.
    for at in ((420, 110), (452, 128), (474, 104), (440, 150), (406, 140), (460, 84)):
        put('scenery.glass-road-stony-ground', at[0], at[1], yaw=pr.uniform(0, TAU), scale=pr.uniform(1.3, 1.7))
    for i in range(3):
        for j in range(2):
            put('scenery.glass-road-tank-small', 396 + i * 5, 120 - j * 5, yaw=0.0, scale=0.9)
    for x, z in ((426, 160), (452, 160), (420, 120), (468, 112)):
        put('scenery.glass-road-lantern', x, z, yaw=0.0, scale=1.0)

    # -- The lake and the grove: the Hollow Stag's knoll in the far shallows, a ring of old
    #    trees and stones round it, moonlight on it, wisps over the water.
    for k in range(7):
        x, z = around(KNOLL, 10, k, 7, 0.2, pr)
        put(pr.choice(['column-01', 'column-02', 'column-03-v0']), x, z, scale=pr.uniform(2.6, 3.2))
    put('glow-flowers', KNOLL[0], KNOLL[1] - 2, scale=3.0, **with_effect({}, 'effect.environment.moonbeam'))
    for at in ((LAKE[0] - 30, LAKE[1] - 4), (LAKE[0] + 6, LAKE[1] - 10), (LAKE[0] - 6, LAKE[1] + 12)):
        put('lake-wisps', at[0], at[1], elevation=SURFACE + 0.1, heightMode='absolute')
    for k in range(24):
        a, d = pr.uniform(0, TAU), pr.uniform(6, 50)
        x, z = LAKE[0] + d * math.cos(a), LAKE[1] + 0.56 * d * math.sin(a)
        if ground.wet(x, z):
            put(pr.choice(PADS), x, z, scale=pr.uniform(1.6, 2.6), elevation=SURFACE + 0.03, heightMode='absolute',
                tint='#3f5f5a')
    for k in range(4):
        x, z = around(LAKE, 30, k, 4, 0.5, pr)
        if ground.wet(x, z):
            put('glow-lily-pads', x, 0.56 * (z - LAKE[1]) + LAKE[1], scale=2.6, elevation=SURFACE + 0.04,
                heightMode='absolute', tint='#a8e8dc')

    # -- The north-west woods: the sap spring under glowing flowers; the surveyor's glade (his
    #    lamp, his crates); the old ant shrine under the moon; the hornets' nest on their ledge;
    #    the meadow's pond and fireflies.
    put('glow-flowers', SAP[0] + 6, SAP[1] - 4, scale=4.0)
    put('glow-flowers', SAP[0] - 7, SAP[1] + 5, scale=3.6)
    put('scenery.glass-road-lantern', GLADE[0] + 6, GLADE[1] - 4, yaw=0.5, scale=1.0, pitch=0.3)
    put('scenery.glass-road.cart-wreck', GLADE[0] - 8, GLADE[1] + 6, yaw=2.0, scale=0.8)
    for k in range(6):
        put(pr.choice(['plant-03-01', 'plant-03-02', 'plant-05', 'plant-06']), GLADE_WAY[2][0] + pr.uniform(-5, 5),
            GLADE_WAY[2][1] + pr.uniform(-5, 5), scale=pr.uniform(3.8, 4.8))
    put('scenery.hollow-broodkeepers-shrine', SHRINE[0], SHRINE[1] - 4, scale=1.0, yaw=0.0)
    put('glow-flowers', SHRINE[0] + 2, SHRINE[1] + 4, scale=2.8, **with_effect({}, 'effect.environment.moonbeam'))
    put('scenery.giants-hornet-nest', HORNETS[0] - 4, HORNETS[1] - 8, scale=0.85, yaw=0.6)
    for at in ((MEADOW[0] + 16, MEADOW[1] - 14), (MEADOW[0] - 4, MEADOW[1] + 22)):
        put('glow-flowers', at[0], at[1], scale=4.0, **with_effect({}, 'effect.environment.fireflies'))
    for k in range(12):
        a, d = pr.uniform(0, TAU), pr.uniform(2, 10)
        x, z = MEADOW_POND[0] + d * math.cos(a), MEADOW_POND[1] + 0.75 * d * math.sin(a)
        if ground.wet(x, z):
            put(pr.choice(PADS), x, z, scale=pr.uniform(1.6, 2.6), elevation=5.69, heightMode='absolute', tint='#4d7068')

    # -- The bog: reeds and cattails, pads on black water, mist.
    for k in range(12):
        x, z = around(BOG_POND, pr.uniform(14, 18), k, 12, 0.3, pr)
        put(pr.choice(['scenery.shore-cattails', 'scenery.woodland-reed-tuft']), x, z, scale=pr.uniform(0.9, 1.3))
    for k in range(12):
        a, d = pr.uniform(0, TAU), pr.uniform(2, 12)
        x, z = BOG_POND[0] + d * math.cos(a), BOG_POND[1] + 0.7 * d * math.sin(a)
        if ground.wet(x, z):
            put(pr.choice(PADS), x, z, scale=pr.uniform(1.6, 2.6), elevation=5.69, heightMode='absolute', tint='#3f5f5a')
    put('lily-pad-b', BOG_POND[0], BOG_POND[1], scale=0.6, elevation=5.68, heightMode='absolute', tint='#2c3f45',
        **with_effect({}, 'effect.environment.river-mist'))

    # -- The briar: thorny dark thickets round the old amber, withered things.
    for k in range(18):
        a, d = pr.uniform(0, TAU), pr.uniform(14, 28)
        x, z = BRIAR[0] + d * math.cos(a), BRIAR[1] + d * math.sin(a)
        if ground.depth(x, z) == 0 and not on_way(x, z, 4) and not in_base(x, z, -6):
            piece = pr.choice(['bush-01', 'bush-03', 'bush-04'] + WITHERED)
            put(piece, x, z, scale=pr.uniform(0.9, 1.3) if piece.startswith('scenery.') else pr.uniform(2.4, 3.6),
                tint='#5a5070')

    # -- The fields: fireflies over the west field and the east bank's.
    for at in (WEST_FIELD, EAST_FIELD):
        put('glow-flowers', at[0] + 18, at[1] - 10, scale=3.8, **with_effect({}, 'effect.environment.fireflies'))
        glow_cluster((at[0] - 20, at[1] + 14), 4, 3, pr)

    # -- Beyond the north edge, great trunks; ancient trees in the corners.
    for x, z, yaw, scale in ((120, -26, 0.4, 0.9), (330, -32, 2.0, 1.0), (480, -20, 4.1, 0.85)):
        put('scenery.giants-beech-trunk', x, z, yaw=yaw, scale=scale)
    for x, z in ((-6, 540), (552, 300), (-10, 200)):
        put('scenery.canopy-ancient-tree', x, z, scale=pr.uniform(1.0, 1.3))

    # -- The stands: dark thickets of bushes, great ferns and stones, caps glowing in them.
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
            elif roll < 0.9:
                glow_cluster((x, z), 2, 1.5, sr, (7, 10))
            else:
                put('tree-01', x, z, scale=sr.uniform(2.6, 3.6))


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
    c.call('edit', label='The Glass Road: places', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': objects + SCENERY}])
    c.call('save', force=True)
    grass(c)
    c.call('save', force=True)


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
    c.call('edit', label='The Glass Road: grass', commands=[
        {'op': 'grid', 'document': D.replace('map.json', 'terrain/grass-cover.grid'), 'element': 'u8',
         'width': span, 'height': span, 'bytes': base64.b64encode(bytes(cells)).decode()}])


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


SET_PIECES = ('hornet-nest', 'beetle-husk', 'snail-shell', 'mega-mushroom', 'leaf-oak', 'glass-road-condenser',
              'glass-road.distillery', 'glass-road.toll-house', 'glass-road.causeway-arch', 'beech-trunk',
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
    c.call('edit', label='The Glass Road: room round the units', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': kept}])


TALL_PIECES = ('stone-01', 'stone-02', 'stone-04', 'stone-05', 'stone-06', 'column', 'treetrunk', 'treeroot', 'tree-0',
               'giants-', 'mega-', 'glow-mushrooms-tall', 'plant-03', 'plant-05', 'plant-06', 'bush-', 'dandelion',
               'daisy', 'standard')


def clear_stage(c, spots, r=10, keep=()):
    """Takes tall pieces away from where scenes stand their actors, so close shots see faces."""
    objects = c.call('read_document', document=SC)['value']['objects']
    kept = [o for o in objects if any(k in o['asset'] for k in keep) or not (
        any(k in o['asset'] for k in TALL_PIECES) and any(math.hypot(o['x'] - p[0], o['z'] - p[1]) < r for p in spots))]
    print('cleared', len(objects) - len(kept), "tall pieces from the scenes' marks")
    c.call('edit', label='The Glass Road: room for the scenes', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': kept}])


SPILL_ITEMS = ['item.resin-salve', 'item.moon-dew', 'item.trailkeeper-flask', 'item.resin-salve', 'item.heartseed',
               'item.moon-dew', 'item.thornband', 'item.quickstep-spurs', 'item.resin-salve', 'item.moon-dew',
               'item.trailkeeper-flask', 'item.resin-salve', 'item.heartseed', 'item.moon-dew', 'item.thornband',
               'item.quickstep-spurs', 'item.resin-salve']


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

    def building(id_, definition, at, owner='none', rot=0.0, activation=None, appearance=None, **state):
        state.setdefault('construction', 'complete')
        extra = {'activation': activation} if activation else {}
        if appearance:
            extra['appearance'] = appearance
        unit(id_, definition, lattice(at, footprint(definition), rot), owner=owner, rot=rot, initialState=state, **extra)

    camps = []

    def camp(id_, members, home, aggro=5, leash=10, aggression='players', **extra):
        cp = {'id': id_, 'members': members, 'home': {'x': home[0], 'y': home[1]}, 'aggroRange': aggro,
              'leash': leash, 'aggression': aggression}
        cp.update(extra)
        camps.append(cp)

    # -- The forward camp: the Nest, two mounds, its Substance, workers and a few guards on its
    #    north edge; the Queen and Oleander walking in, Korrath waiting for them.
    building('camp.nest', 'building.ants.fort', NEST, owner='player.1', inventory={'item.nectar': 650})
    building('camp.mound', 'building.ants.house', [NEST[0] + 22, NEST[1] + 18], owner='player.1')
    building('camp.mound.1', 'building.ants.house', [NEST[0] + 28, NEST[1] + 2], owner='player.1')
    building('camp.deposit', 'building.neutral.corrupted-root', s([NEST[0] + 30, NEST[1] + 24], 4))
    for k in range(6):
        unit(f'camp.worker.{k}', 'unit.ants.settler', s([NEST[0] - 26 + (k % 3) * 3, NEST[1] + 20 + (k // 3) * 3], 1.2),
             rot=180)
    for k, (dx, kind) in enumerate(((-8, 'warrior'), (0, 'warrior'), (8, 'warrior'), (-12, 'archer'), (12, 'archer'))):
        unit(f'camp.guard.{k}', 'unit.ants.' + kind, s([CAMP[0] + dx, CAMP[1] - 48 + abs(dx) * 0.4], 1.5), rot=0)
    unit('queen', 'unit.ants.queen', s([CAMP[0] + 4, CAMP[1] + 38], 2), rot=315, initialState={'experience': 720})
    unit('oleander', 'unit.ants.royal-alchemist', s([CAMP[0] - 4, CAMP[1] + 41], 1.5), rot=315,
         initialState={'experience': 400})
    korrath = s([CAMP[0] + 2, CAMP[1] - 18], 2)
    unit('korrath', 'unit.ants.marshal', korrath, rot=180, initialState={'experience': 400})
    P['q_meet'] = s([korrath[0], korrath[1] + 12], 2)
    P['o_meet'] = s([korrath[0] - 9, korrath[1] + 16], 1.5)
    P['camp_reset'] = [CAMP[0], CAMP[1] - 24]
    P['korrath'] = korrath
    P['rubble'] = [RUBBLE[0], RUBBLE[1]]
    for k, item in enumerate(('item.resin-salve', 'item.moon-dew')):
        building(f'camp.cache.{k}', 'building.neutral.amber-cache', s([CAMP[0] - 36 + k * 8, CAMP[1] + 34], 2),
                 inventory={item: 1})
    # -- The old tunnel: rubble across the hollow at the camp's north-west edge; its mounds.
    building('tunnel.rubble', 'building.neutral.rubble', s(RUBBLE, 3), rot=90.0)
    building('tunnel.in', 'building.ants.house', s(TUNNEL_IN, 3), owner='player.1', activation='script')
    building('tunnel.out', 'building.ants.house', s(TUNNEL_OUT, 3), owner='player.1', activation='script')
    P['tunnel_reset'] = [RUBBLE[0] - 8, RUBBLE[1] - 4]

    # -- The station: the Great Bastion and the condenser behind it, the War Lodge, the Engine
    #    Yard and the Alembic that keep its garrison filled, two wells; the gate's two leaves
    #    across the ramp's foot; watchtowers and arc towers on the lip and through the yard; Vosk
    #    and his guard. A garrison lost is trained again while the buildings that train it stand.
    building('station.bastion', 'building.beetles.great-bastion', [CONDENSER[0] + 40, CONDENSER[1] - 8], owner='player.2')
    building('station.lodge', 'building.beetles.war-lodge', [458, 160], owner='player.2')
    building('station.yard', 'building.beetles.engine-yard', [486, 96], owner='player.2')
    building('station.alembic', 'building.beetles.alembic', [CONDENSER[0] - 18, CONDENSER[1] - 6], owner='player.2')
    for k, at in enumerate(((416, 132), (476, 128))):
        building(f'station.deposit.{k}', 'building.neutral.corrupted-root', s(at, 5))
        building(f'station.well.{k}', 'building.beetles.substance-well', s(at, 5), owner='player.2')
    # The gate's leaves: across the gated ramp's foot, where it meets the terrace.
    gate_ramp = next(r for o in c.call('map_outlines', map=M, op='list')['outlines'] for r in o.get('ramps', [])
                     if r['levels'] == [4, 3])
    ramp_foot = [round(gate_ramp['at'][0] + gate_ramp['falls'][0] * (gate_ramp['length'] + 2)),
                 round(gate_ramp['at'][1] + gate_ramp['falls'][1] * (gate_ramp['length'] + 2))]
    print('gate ramp', gate_ramp['at'], gate_ramp['falls'], 'foot', ramp_foot)
    for k, dx in enumerate((-8, 8)):
        building('station.gate' + ('' if k == 0 else '.1'), 'building.neutral.beetle-gate',
                 [ramp_foot[0] + dx, ramp_foot[1]], owner='player.5',
                 appearance={'asset': 'asset.models.environment.glass-road-timber-gate'})
    P['gate_q'] = s([ramp_foot[0], ramp_foot[1] + 16], 2)
    P['gate_o'] = s([ramp_foot[0] - 10, ramp_foot[1] + 22], 1.5)
    P['gate_k'] = s([ramp_foot[0] + 10, ramp_foot[1] + 22], 1.5)
    P['gate_vosk'] = s([GATE[0], GATE[1] - 14], 1.5)
    P['vosk_post'] = s([CONDENSER[0] + 18, CONDENSER[1] + 22], 1.5)
    P['gate_reset'] = [ramp_foot[0], ramp_foot[1] + 18]
    for k, at in enumerate(((GATE[0] - 22, GATE[1] - 8), (GATE[0] + 22, GATE[1] - 8))):
        building(f'station.tower.{k}', 'building.beetles.hornwatch', s(at, 3), owner='player.2')
    for k, at in enumerate(((GATE[0] - 10, GATE[1] - 30), (GATE[0] + 34, GATE[1] - 44), (CONDENSER[0] + 6, CONDENSER[1] + 34))):
        building(f'station.arc.{k}', 'building.beetles.arc-tower', s(at, 3), owner='player.2')
    unit('vosk', 'unit.beetles.coilkeeper', s([CONDENSER[0] + 14, CONDENSER[1] + 20], 2), owner='player.2', rot=180,
         initialState={'experience': 1120})
    guard = [('shield', 'shieldbearer', (GATE[0] - 8, GATE[1] - 22)), ('shield', 'shieldbearer', (GATE[0] + 8, GATE[1] - 22)),
             ('shield', 'shieldbearer', (CONDENSER[0] - 4, CONDENSER[1] + 26)),
             ('bolter', 'bolter', (GATE[0] - 14, GATE[1] - 30)), ('bolter', 'bolter', (GATE[0] + 14, GATE[1] - 30)),
             ('bolter', 'bolter', (CONDENSER[0] + 26, CONDENSER[1] + 28)),
             ('juggernaut', 'juggernaut', (GATE[0], GATE[1] - 36)), ('warden', 'warden', (CONDENSER[0] - 6, CONDENSER[1] + 14))]
    counts = {}
    stand_back = ['vosk']
    for role, kind, at in guard:
        n = counts.get(role, 0)
        counts[role] = n + 1
        id_ = f'station.{role}.{n}'
        unit(id_, 'unit.beetles.' + kind, s(at, 1.5), owner='player.2', rot=180)
        stand_back.append(id_)
    unit('station.tinker.0', 'unit.beetles.worker', s([494, 60], 1.5), owner='player.2', rot=200)
    unit('station.tinker.1', 'unit.beetles.worker', s([490, 150], 1.5), owner='player.2', rot=200)
    P['cond'] = [CONDENSER[0], CONDENSER[1]]
    P['cond_q'] = s([CONDENSER[0], CONDENSER[1] + 12], 1.5)
    P['cond_o'] = s([CONDENSER[0] + 8, CONDENSER[1] + 15], 1.2)
    P['cond_k'] = s([CONDENSER[0] - 12, CONDENSER[1] + 15], 1.2)
    P['stand_back'] = s([494, 128], 2)
    # -- The forecourt: the road's last guard before the gate (the outposts' player: once broken,
    #    it stays broken; only the garrison behind the gate comes back).
    for k, (dx, dz, kind) in enumerate(((-14, -6, 'shieldbearer'), (14, -6, 'shieldbearer'), (-6, 4, 'bolter'),
                                        (6, 4, 'bolter'), (0, 12, 'warden'))):
        unit(f'forecourt.{k}', 'unit.beetles.' + kind, s([TERRACE[0] + 14 + dx, TERRACE[1] - 6 + dz], 1.5),
             owner='player.5', rot=180)
    for k, at in enumerate(((TERRACE[0] - 24, TERRACE[1] - 14), (TERRACE[0] + 40, TERRACE[1] - 16))):
        building(f'forecourt.arc.{k}', 'building.beetles.arc-tower', s(at, 3), owner='player.5')

    # -- The road's outposts (their own player: nothing comes back once broken).
    def outpost(name, at, towers, men, well):
        for k, t in enumerate(towers):
            building(f'outpost.{name}.tower.{k}', 'building.beetles.hornwatch', s(t, 3), owner='player.5')
        for k, (dx, dz, kind) in enumerate(men):
            unit(f'outpost.{name}.{kind}.{k}', 'unit.beetles.' + kind, s([at[0] + dx, at[1] + dz], 1.5),
                 owner='player.5', rot=270)
        building(f'outpost.{name}.deposit', 'building.neutral.corrupted-root', s(well, 5))
        building(f'outpost.{name}.well', 'building.beetles.substance-well', s(well, 5), owner='player.5')
    outpost('west', OUTPOST_W, [(OUTPOST_W[0] + 4, OUTPOST_W[1] - 18), (OUTPOST_W[0] + 4, OUTPOST_W[1] + 18)],
            [(-8, -6, 'shieldbearer'), (-8, 6, 'shieldbearer'), (6, -8, 'bolter'), (6, 8, 'bolter'), (12, 0, 'warden')],
            (OUTPOST_W[0] + 12, OUTPOST_W[1] + 34))
    building('outpost.west.arc', 'building.beetles.arc-tower', s([OUTPOST_W[0] + 16, OUTPOST_W[1] - 14], 3),
             owner='player.5')
    outpost('east', OUTPOST_E, [(OUTPOST_E[0] - 18, OUTPOST_E[1] - 4), (OUTPOST_E[0] + 18, OUTPOST_E[1] - 4)],
            [(-8, 2, 'shieldbearer'), (8, 2, 'shieldbearer'), (-4, -8, 'bolter'), (4, -8, 'bolter'),
             (0, -14, 'juggernaut')], (OUTPOST_E[0] + 34, OUTPOST_E[1] + 22))
    building('outpost.east.arc', 'building.beetles.arc-tower', s([OUTPOST_E[0], OUTPOST_E[1] - 16], 3),
             owner='player.5')

    # -- The caravans (scripted along the road), and what their carts spill.
    route = [ROAD[0]] + [p for p in ROAD[1:] + UPROAD[1:-1]]
    P_route = [[round(x), round(z)] for x, z in route]
    first = s([ROAD[0][0] + 40, ROAD[0][1]], 2)
    for n in range(6):
        for i in range(2):
            unit(f'caravan.{n}.cart.{i}', 'unit.beetles.supply-cart', [first[0] + 6 * i, first[1] - 3 + 6 * i],
                 owner='player.3', rot=90, activation='script')
            unit(f'caravan.{n}.guard.{i}', 'unit.beetles.bolter', [first[0] - 7, first[1] - 3 + 6 * i], owner='player.3',
                 rot=90, activation='script')
    spills = []
    for k, (x, z, tx, tz) in enumerate(walk(smooth(ROAD + UPROAD[1:-1], 6), 24.0)):
        if len(spills) >= len(SPILL_ITEMS):
            break
        side = 6 if k % 2 else -6
        p = s([x - tz * side, z + tx * side], 1.0)
        spills.append(p)
        unit(f'spill.{len(spills) - 1}', SPILL_ITEMS[len(spills) - 1], p, owner='none', rot=0, activation='script')

    # -- The toll house: a beetle trader, the engineer asleep, crates.
    building('toll.peddler', 'building.neutral.merchant', [TOLL[0] - 6, TOLL[1] - 4], wares=[
        {'item': 'item.resin-salve', 'price': [{'item': 'item.nectar', 'amount': 75}], 'stock': 3, 'restockTicks': 2400},
        {'item': 'item.moon-dew', 'price': [{'item': 'item.nectar', 'amount': 75}], 'stock': 2, 'restockTicks': 2400},
        {'item': 'item.trailkeeper-flask', 'price': [{'item': 'item.nectar', 'amount': 125}], 'stock': 2,
         'restockTicks': 3600},
        {'item': 'item.barkguard', 'price': [{'item': 'item.nectar', 'amount': 150}], 'stock': 1, 'restockTicks': 7200},
        {'item': 'item.firefly-pendant', 'price': [{'item': 'item.nectar', 'amount': 175}], 'stock': 1,
         'restockTicks': 7200},
        {'item': 'item.stormwing-spurs', 'price': [{'item': 'item.nectar', 'amount': 325}], 'stock': 1,
         'restockTicks': 12000},
        {'item': 'item.amber-carapace', 'price': [{'item': 'item.nectar', 'amount': 400}], 'stock': 1,
         'restockTicks': 12000}])
    eng = s([TOLL[0] - 14, TOLL[1] + 10], 1.5)
    unit('engineer', 'unit.beetles.worker', eng, owner='player.4', rot=30)
    building('toll.crate.0', 'building.neutral.supply-crate', s([TOLL[0] - 18, TOLL[1] + 2], 2),
             inventory={'item.resin-salve': 1})
    building('toll.crate.1', 'building.neutral.supply-crate', s([TOLL[0] - 20, TOLL[1] + 10], 2),
             lootPool='loot.camp.easy')

    # -- Springs, deposits, the places off the road and their camps.
    building('spring.sap', 'building.neutral.sap-spring', SAP)
    building('spring.dew', 'building.neutral.dew-spring', s([EAST_FIELD[0] + 20, EAST_FIELD[1] + 18], 4))
    building('briar.deposit', 'building.neutral.corrupted-root', s([BRIAR[0] - 18, BRIAR[1] + 12], 4))
    building('graveyard.deposit', 'building.neutral.corrupted-root', s([GRAVEYARD[0] + 4, GRAVEYARD[1] + 14], 4))
    building('meadow.deposit', 'building.neutral.corrupted-root', s([MEADOW[0] - 20, MEADOW[1] + 18], 4))
    gl = s(GLADE, 2)
    unit('glade.0', 'unit.neutral.spitter', s([gl[0] - 4, gl[1] - 4]), owner='none', rot=150)
    unit('glade.1', 'unit.neutral.webling', s([gl[0] + 4, gl[1] - 2]), owner='none', rot=150)
    unit('glade.2', 'unit.neutral.webling', s([gl[0] - 2, gl[1] + 5]), owner='none', rot=150)
    camp('glade', ['glade.0', 'glade.1', 'glade.2'], gl, lootPool='loot.camp.easy')
    unit('glade.satchel', 'item.amber-carapace', s([gl[0] - 8, gl[1] - 8], 1.0), owner='none', rot=0)
    building('glade.crate', 'building.neutral.supply-crate', s([gl[0] + 10, gl[1] - 6], 2),
             inventory={'item.moon-dew': 1, 'item.heartseed': 1})
    hn = s(HORNETS, 2)
    unit('hornets.0', 'unit.neutral.nest-mother', s([hn[0], hn[1] - 4]), owner='none', rot=180)
    unit('hornets.1', 'unit.neutral.hornet-guard', s([hn[0] - 6, hn[1] + 4]), owner='none', rot=180)
    camp('hornets', ['hornets.0', 'hornets.1'], hn, aggro=6, leash=9, fixedDrops=['item.warcaller-standard'])
    bg = s([BOG_POND[0] + 4, BOG_POND[1] - 18])
    unit('bog.0', 'unit.neutral.tadpole-spirit', bg, owner='none', rot=0)
    unit('bog.1', 'unit.neutral.young-toad', s([bg[0] - 6, bg[1] + 4]), owner='none', rot=20)
    unit('bog.2', 'unit.neutral.tree-frog', s([bg[0] + 6, bg[1] + 4]), owner='none', rot=340)
    camp('bog', ['bog.0', 'bog.1', 'bog.2'], bg, fixedDrops=['item.restoration-draught'])
    br = s([BRIAR[0] - 12, BRIAR[1] - 2])   # clear of the expansion's hall spot
    unit('briar.0', 'unit.neutral.briar-hulk', s([br[0] - 4, br[1]]), owner='none', rot=270)
    unit('briar.1', 'unit.neutral.bloom-witch', s([br[0] + 2, br[1] + 6]), owner='none', rot=250)
    camp('briar', ['briar.0', 'briar.1'], br, lootPool='loot.camp.medium')
    kn = s(KNOLL, 3)
    unit('stag.0', 'unit.neutral.hollow-stag', kn, owner='none', rot=270)
    unit('stag.1', 'unit.neutral.willow-wisp', s([kn[0] - 8, kn[1] - 4], 1.5), owner='none', rot=270)
    unit('stag.2', 'unit.neutral.willow-wisp', s([kn[0] - 6, kn[1] + 6], 1.5), owner='none', rot=270)
    camp('stag', ['stag.0', 'stag.1', 'stag.2'], kn, fixedDrops=['item.royal-crest'])
    sh = s(SHRINE, 2)
    unit('shrine.0', 'unit.neutral.willow-wisp', s([sh[0] - 5, sh[1] + 4], 1.5), owner='none')
    unit('shrine.1', 'unit.neutral.willow-wisp', s([sh[0] + 5, sh[1] + 4], 1.5), owner='none')
    camp('shrine', ['shrine.0', 'shrine.1'], sh, aggro=3, leash=8, aggression='passive', lootPool='loot.camp.medium')
    unit('shrine.chalice', 'item.moonwell-chalice', s([sh[0], sh[1] - 1], 1.0), owner='none', rot=0)
    gy = s([GRAVEYARD[0] - 4, GRAVEYARD[1] - 6])
    unit('graveyard.0', 'unit.neutral.violet-sporeling', s([gy[0] - 3, gy[1]]), owner='none')
    unit('graveyard.1', 'unit.neutral.violet-sporeling', s([gy[0] + 4, gy[1] + 3]), owner='none')
    camp('graveyard', ['graveyard.0', 'graveyard.1'], gy, lootPool='loot.camp.easy')

    ways = WAY_LINES + [smooth(CAUSEWAY)]
    bases = [(b, 52 if k == 'camp' else 20) for k, b in BASES.items()]
    clear_round(c, [e['position'] for e in E if e.get('activation') != 'script' or e['id'].startswith('tunnel')],
                ways, bases)
    clear_stage(c, [P[k] for k in ('q_meet', 'o_meet', 'gate_q', 'gate_o', 'gate_k', 'gate_vosk', 'cond_q', 'cond_o',
                                   'cond_k')] + [korrath], 10, keep=('glass-road-condenser', 'glass-road.distillery'))

    R = lambda id_, at, r: {'id': id_, 'x': round(at[0]), 'y': round(at[1]), 'radius': r}
    regions = [R('camp', CAMP, 46), R('gate', P['gate_q'], 14), R('forecourt', [GATE[0], GATE[1] - 22], 10),
               R('station', [STATION[0] + 6, STATION[1] - 6], 52), R('condenser', CONDENSER, 12),
               R('rubble', RUBBLE, 16), R('toll', TOLL, 20), R('engineer', eng, 14), R('road-west', [44, 336], 10),
               R('outpost-w', OUTPOST_W, 30), R('bog', BOG, 36), R('briar', BRIAR, 34), R('grove', KNOLL, 34),
               R('glade', GLADE, 20)]
    cameras = [
        cam('tunnel-out', TUNNEL_OUT, [TUNNEL_OUT[0] - 26, TUNNEL_OUT[1] + 34], 46, 30, height=2),
        cam('gate-rise', (GATE[0], GATE[1] - 4), [GATE[0] - 4, GATE[1] + 46], 48, 16, height=3),
        cam('cond-rise', CONDENSER, [CONDENSER[0] + 10, CONDENSER[1] + 44], 40, 14, height=6, fov=38),
    ]
    old = c.call('read_document', document=D)['value']['mission']
    players = old['players']
    for pl in players:
        for wave in pl.get('ai', {}).get('waves', []):
            wave['every'] = 240
            wave.setdefault('grow', {})['every'] = 4
            wave['target'] = {'region': 'camp'}
    section = {'objectives': old['objectives'], 'players': players, 'regions': regions, 'cameras': cameras}
    base_list = [{'id': f'base.{k}', 'kind': 'expansion', 'x': b[0], 'z': b[1], 'turn': 'w' if k == 'camp' else 'n',
                  'fruit': 'building.neutral.physalis', 'decal': {'set': 'bases', 'piece': 'pad'}}
                 for k, b in BASES.items()]
    c.call('edit', label='The Glass Road: units, camps and the mission', commands=[
        {'op': 'set', 'document': D, 'pointer': '/entities', 'value': E},
        {'op': 'set', 'document': D, 'pointer': '/camps', 'value': camps},
        {'op': 'set', 'document': D, 'pointer': '/bases', 'value': base_list},
        {'op': 'set', 'document': D, 'pointer': '/mission', 'value': section},
        {'op': 'set', 'document': D, 'pointer': '/landscape', 'value': {'environment': {
            'hour': 22.0, 'playing': False, 'weather': {'kind': 'enchantedForest'},
            'atmosphere': 'atmosphere.enchanted-forest-night'}}},
    ])
    c.call('save', force=True)
    lua = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'glass_road.lua')).read()
    P['stand_back_list'] = None
    points = '\n'.join(f'  {k} = {{ {v[0]}, {v[1]} }},' for k, v in sorted(P.items()) if v is not None)
    lua = lua.replace('-- POINTS --', points)
    lua = lua.replace('-- SPILLS --', ', '.join(f'{{ {p[0]}, {p[1]} }}' for p in spills))
    lua = lua.replace('-- ROUTE --', ', '.join(f'{{ {p[0]}, {p[1]} }}' for p in P_route))
    lua = lua.replace('-- STAND_BACK --', ', '.join(f'"{i}"' for i in stand_back))
    fx = {k: effect(f'effect.scene.glass-road.{k.replace("_", "-")}') for k in ('condenser_wakes', 'tunnel_opens',
                                                                              'cart_spill', 'gate_breaks')}
    fx['condenser_glow'] = effect('effect.environment.condenser-glow')
    lua = lua.replace('-- FX --', '\n'.join(f'  {k} = "{v}",' for k, v in fx.items() if v))
    open(MISSION, 'w').write(lua)
    print('mission written:', len(E), 'entities,', len(camps), 'camps,', len(regions), 'regions')


def picture(c, out):
    c.picture(M, out, scale=2)
    print('picture', out)


if __name__ == '__main__':
    c = mcp.Client()
    if '--fresh' in sys.argv:
        c.call('edit', label='The Glass Road: playable area, by night', commands=[
            {'op': 'set', 'document': D, 'pointer': '/bases', 'value': []},
            {'op': 'set', 'document': D, 'pointer': '/entities', 'value': []},
            {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
            {'op': 'set', 'document': D, 'pointer': '/playable',
             'value': {'x': B, 'z': B, 'width': SIZE - 2 * B, 'height': SIZE - 2 * B}},
        ])
    if '--dress' not in sys.argv and '--mission' not in sys.argv:
        terrain(c)
    out = os.environ.get('PICTURE', '/tmp/glass-road.png')
    picture(c, out)
    if '--terrain' in sys.argv:
        c.call('save', force=True)
        sys.exit(0)
    if '--mission' not in sys.argv:
        dress(c)
    mission_section(c)
    print(c.call('problems'))
