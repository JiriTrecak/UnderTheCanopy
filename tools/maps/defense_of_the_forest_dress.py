"""Dresses Defense of the Forest (D198) after `defense_of_the_forest.py` built it: groves
through the forest floor, trees and clumps crowding the lanes' and jungles' edges, ferns,
roots and rubble along the plateaus' cliffs, reeds and flowers along the brook and the lily
lake, glow plants by the wells and the River Queen's pool, worn earth down the lanes, and
grass. The play keeps its open ground: nothing stands on a lane, in a base or at a camp.

Run with your own server up, after the build:
`CANOPY_MCP_PORT=7465 python3 tools/maps/defense_of_the_forest_dress.py`."""
import math, os, random, sys, base64, zlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp
import defense_of_the_forest as dotf
from silver_lake import Ground, noise, _hash, near_line, weather

M, SIZE, PACKAGE = dotf.M, dotf.SIZE, dotf.PACKAGE
D = dotf.D
SC = D.replace('map.json', 'scenery.json')
TAU = math.tau
EARTH, STONE, MOSS, LITTER, PEBBLES, PAVING = 1, 2, 4, 6, 7, 8

mx, mz = dotf.mx, dotf.mz


def four(line):
    """A west-north line and its three mirrors."""
    return [line, [mx(p) for p in line], [mz(p) for p in line], [mx(mz(p)) for p in line]]


LANES = []
for lane in (dotf.NORTH, dotf.MIDDLE, dotf.SOUTH):
    LANES += [lane, [mx(p) for p in lane]]
WAYS = [q for way in dotf.JUNGLE_WAYS for q in four(way)]
BASE_CENTRES = [(78, 224), (SIZE - 78, 224)]
CAMP_HOMES = [h for _, home, _, _ in dotf.CAMPS for h in (home, mz(home), mx(home), mx(mz(home)))]
WELLS = [dotf.REGIONS['well-n'][0], dotf.REGIONS['well-s'][0]]
SHOPS = [dotf.LAKE_SHOP, dotf.bx(dotf.LAKE_SHOP)]

SCENERY = []
rng = random.Random(19)
IDS = None


def has(asset):
    global IDS
    if IDS is None:
        import glob, json
        IDS = set()
        for f in glob.glob(os.path.join(dotf.ROOT, 'base', 'scenery', '**', '*.json'), recursive=True):
            try:
                IDS.add(json.load(open(f)).get('id'))
            except (ValueError, AttributeError):
                pass
    return asset in IDS


def put(asset, x, z, yaw=None, scale=1.0, **extra):
    if '.' not in asset:
        asset = 'scenery.ancient.' + asset
    if not has(asset):
        return False
    o = {'id': f'dress.{len(SCENERY)}', 'asset': asset, 'x': round(x, 2), 'z': round(z, 2),
         'yaw': round(rng.uniform(0, TAU) if yaw is None else yaw, 3), 'scale': round(scale, 3)}
    o.update(extra)
    SCENERY.append(o)
    return True


def mirrors4(p):
    return [p, mx(p), mz(p), mx(mz(p))]


KNOLLS = mirrors4(dotf.KNOLL)
CLEAR_SPOTS = [(h, r + 2) for (c0, r) in dotf.CLEARINGS for h in mirrors4(c0)]
RAMP_SPOTS = ([q for p in dotf.RIVER_RAMPS for q in mirrors4(p)]
              + [q for p in dotf.LAKE_RAMPS for q in (p, mx(p))]
              + [q for p in dotf.BASE_RAMPS for q in (p, mx(p))]
              + [[k[0] + (dotf.KNOLL_RAMP[0] - dotf.KNOLL[0] + d) * (1 if k[0] < SIZE / 2 else -1), k[1]]
                 for k in KNOLLS for d in (0, -12)])   # a knoll ramp's top and its foot


def kept_clear(x, z, extra=0.0):
    """The play's open ground: lanes, ways, bases, camps and their knolls, ramps, the river
    valley, wells, shops."""
    if near_line(x, z, LANES, 11 + extra) or near_line(x, z, WAYS, 6 + extra):
        return True
    if any(math.hypot(x - a, z - b) < 58 + extra for a, b in BASE_CENTRES):
        return True
    if any(math.hypot(x - a, z - b) < r + extra for (a, b), r in CLEAR_SPOTS):
        return True
    if any(math.hypot(x - a, z - b) < 16 + extra for a, b in KNOLLS):
        return True
    if any(math.hypot(x - a, z - b) < 13 + extra for a, b in RAMP_SPOTS):
        return True
    if any(math.hypot(x - a, z - b) < 10 + extra for a, b in WELLS + SHOPS):
        return True
    return any(dotf.in_valley(x + dx, z + dz) for dx, dz in ((0, 0), (3, 0), (-3, 0), (0, 3), (0, -3)))


def inside(poly, x, z):
    hit = False
    for (ax, az), (bx, bz) in zip(poly, poly[1:] + poly[:1]):
        if (az > z) != (bz > z) and x < ax + (bx - ax) * (z - az) / (bz - az):
            hit = not hit
    return hit


def jungle_trees(ground):
    """DotA's jungle: small trees, each a blocker, thick between the lanes with glades and
    juke paths where the noise thins them; the ways, camps and ramps open."""
    tr = random.Random(41)
    loop = dotf.interior()
    spots = []
    step = 3.7
    for gz in range(int(SIZE / step)):
        for gx in range(int(SIZE / step)):
            x = gx * step + (step / 2 if gz % 2 else 0) + tr.uniform(-0.6, 0.6)
            z = gz * step + tr.uniform(-0.6, 0.6)
            if not inside(loop, x, z) or ground.depth(x, z) > 0 or ground.wet(x, z):
                continue
            if kept_clear(x, z):
                continue
            if noise(x, z, 17, 26) < 0.4 or tr.random() < 0.06:
                continue
            spots.append((x, z))
    for x, z in spots:
        put('scenery.ancient.jungle-tree', x, z, scale=tr.uniform(2.3, 2.9))
    print(len(spots), 'jungle trees')


def loops(mask, w, h, step):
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
    """The forest floor two cells in from its edge, as rings."""
    w = h = (SIZE + 32) // step
    mask = []
    for j in range(h):
        for i in range(w):
            x, z = -16 + (i + 0.5) * step, -16 + (j + 0.5) * step
            mask.append(ground.depth(x, z) > 2 and not ground.wet(x, z))
    return [simplify(r, 0.9) for r in loops(mask, w, h, step) if len(r) > 8]


def frame(c, ground):
    for p in c.call('map_patch', map=M, op='list').get('patches', []):
        c.call('map_patch', map=M, op='delete', id=p['id'])
    rings = forest_rings(ground)
    print(len(rings), 'forest rings')
    c.call('map_patch', map=M, op='create', recipe='patch.ancient-grove', outline=rings, seed=3, density=3.0)


def edges(c):
    """Cliffs, the brook and the lake: ferns, roots, rubble, reeds and flowers."""
    def scatter(set_id, line, **kw):
        c.call('map_scatter', map=M, op='scatter', set=set_id, points=line, **kw)
    seed = 100
    ramps = RAMP_SPOTS
    for o in c.call('map_outlines', map=M, op='list')['outlines']:
        if o.get('kind') not in ('ground', None):
            continue
        line = o['points'] + [o['points'][0]]
        runs, run = [], []
        for p in line:
            if any(math.hypot(p[0] - a, p[1] - b) < 18 for a, b in ramps):
                if len(run) > 1:
                    runs.append(run)
                run = []
            else:
                run.append(p)
        if len(run) > 1:
            runs.append(run)
        for run in runs:
            seed += 7
            scatter('scatter.ancient-ferns', run, radius=7, density=0.5, mode='rim', reach=3, seed=seed)
            scatter('scatter.ancient-roots', run, radius=8, density=0.14, mode='foot', reach=5, seed=seed + 1)
            scatter('scatter.ancient-ferns', run, radius=8, density=0.5, mode='foot', reach=6, seed=seed + 2)
            scatter('scatter.ancient-rubble', run, radius=8, density=0.3, mode='foot', reach=5, seed=seed + 3)
    # The river's banks: reeds and ferns along the water's edge under the valley's cliffs,
    # the ramps left open.
    ring = dotf.valley_ring()
    runs, run = [], []
    for p in ring + ring[:1]:
        if any(math.hypot(p[0] - a, p[1] - b) < 14 for a, b in RAMP_SPOTS) or near_line(p[0], p[1], LANES, 12):
            if len(run) > 1:
                runs.append(run)
            run = []
        else:
            run.append(p)
    if len(run) > 1:
        runs.append(run)
    for run in runs:
        seed += 7
        scatter('scatter.ancient-reeds', run, radius=5, density=0.85, mode='bank', reach=3, seed=seed + 1)
        scatter('scatter.ancient-ferns', run, radius=6, density=0.5, mode='bank', reach=5, seed=seed)
        scatter('scatter.ancient-flowers', run, radius=6, density=0.15, mode='bank', reach=6, seed=seed + 2)


def clumps(c, ground):
    """Doodads crowd the forest's edge along the open ground; the play stays clear."""
    cr = random.Random(55)
    made = 0
    def scatter(set_id, q, r, density, scale=None):
        extra = {'scale': scale} if scale else {}
        c.call('map_scatter', map=M, op='scatter', set=set_id, points=[q], radius=r, density=density,
               seed=cr.randint(1, 10 ** 6), **extra)
    step = 7
    for gz in range(4, SIZE // step - 3):
        for gx in range(4, SIZE // step - 3):
            x, z = gx * step + cr.uniform(-3, 3), gz * step + cr.uniform(-3, 3)
            if ground.depth(x, z) > 0 or ground.wet(x, z) or ground.clear(x, z) > 5 or cr.random() < 0.3:
                continue
            if kept_clear(x, z):
                continue
            q = [x, z]
            pick = cr.random()
            if pick < 0.38:
                scatter('scatter.ancient-ferns', q, cr.uniform(4, 6), 0.6, [3.0, 5.0])
            elif pick < 0.58:
                scatter('scatter.ancient-flowers', q, cr.uniform(4, 6), 0.5, [4.0, 6.0])
            elif pick < 0.68:
                scatter('scatter.ancient-rubble', q, cr.uniform(3, 5), 0.5, [2.0, 3.5])
            elif pick < 0.8:
                for k in range(cr.randint(3, 6)):
                    a, d = cr.uniform(0, TAU), cr.uniform(0, 3.5)
                    put(cr.choice(['mushrooms-01-01', 'mushrooms-01-02', 'mushrooms-02-01', 'mushrooms-02-02',
                                   'mushrooms-03-01', 'mushrooms-03-02', 'mushrooms-03-03']),
                        x + d * math.cos(a), z + d * math.sin(a), scale=cr.uniform(4, 8))
            elif pick < 0.88:
                put(cr.choice(['treetrunk-01', 'treetrunk-02', 'treetrunk-03', 'treetrunk-04']), x, z,
                    scale=cr.uniform(3, 4.2))
                scatter('scatter.ancient-ferns', q, 5, 0.3)
            else:
                for k in range(cr.randint(2, 4)):
                    a, d = cr.uniform(0, TAU), cr.uniform(0, 4)
                    put(cr.choice(['stone-01', 'stone-02', 'stone-04', 'stone-06']),
                        x + d * math.cos(a), z + d * math.sin(a), scale=cr.uniform(2.2, 4.0))
                scatter('scatter.ancient-ferns', q, 5, 0.35)
            made += 1
    print(made, 'clumps')


TALL = {'tree-01': 8.7, 'tree-02': 11.7, 'tree-03': 15.0}
TAN = math.tan(math.radians(56))


def camera_safe(objects, ground):
    """A tall tree south of open ground hides it from the camera: cut it to what shows."""
    kept = []
    for o in objects:
        per = TALL.get(o['asset'].rsplit('.', 1)[-1])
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
                if 0 <= x < SIZE and 0 <= z < SIZE and ground.depth(x, z) == 0 and not ground.wet(x, z):
                    allowed = min(allowed, ground.height(x, z) - base + TAN * max(dd - crown * 0.5, 0) - 3)
        if allowed >= h:
            kept.append(o)
        elif allowed / per >= 2.4:
            o['scale'] = round(allowed / per, 3)
            kept.append(o)
        elif allowed > 6:
            o['asset'] = 'scenery.ancient.' + ['bush-01', 'bush-02', 'bush-03', 'bush-04'][int(o['x'] * 7 + o['z']) % 4]
            o['scale'] = round(min(3.4, allowed / 3.2), 3)
            kept.append(o)
    return kept


def trees(ground):
    """Trees lean over the open ground from the forest's edge."""
    tr = random.Random(29)
    spots = []
    for _ in range(60000):
        x, z = tr.uniform(-10, SIZE + 10), tr.uniform(-10, SIZE + 10)
        d = ground.depth(x, z)
        if not 2.5 <= d < 9 or ground.wet(x, z):
            continue
        if all(math.hypot(x - a, z - b) > 10 for a, b in spots):
            spots.append((x, z))
    for x, z in spots:
        put(tr.choice(['tree-01', 'tree-01', 'tree-02', 'tree-03']), x, z, scale=tr.uniform(2.8, 4.4))
    print(len(spots), 'trees')


def glow(at, n, r, rr):
    for k in range(n):
        a, d = rr.uniform(0, TAU), r * math.sqrt(rr.random())
        put(rr.choice(['glow-mushrooms', 'glow-mushrooms-tall', 'glow-flowers']),
            at[0] + d * math.cos(a), at[1] + d * math.sin(a), scale=rr.uniform(0.8, 1.3))


def places():
    """Glow at the wells, the hollow and the bases' backs; lilies on the lake."""
    pr = random.Random(81)
    for w in WELLS:
        for side in (-1, 1):
            glow([w[0] + side * 9, w[1]], 5, 3, pr)
    # The Queen's pool: glowing lilies round her, glow on its rim above.
    for k in range(6):
        a = k / 6 * TAU + 0.3
        put('glow-lily-pads', dotf.PIT[0] + 9 * math.cos(a), dotf.PIT[1] + 9 * math.sin(a), scale=pr.uniform(2.4, 3.2),
            elevation=dotf.SURFACE + 0.04, heightMode='absolute', tint='#a8e8dc')
    for k in range(8):
        a = k / 8 * TAU
        if math.sin(a) > 0.6:
            continue   # the neck to the river stays open
        glow([dotf.PIT[0] + 18 * math.cos(a), dotf.PIT[1] + 18 * math.sin(a)], 3, 1.5, pr)
    for cx, cz in BASE_CENTRES:
        back = -1 if cx < SIZE / 2 else 1
        glow([cx + back * 40, cz - 34], 6, 5, pr)
        glow([cx + back * 40, cz + 34], 6, 5, pr)
    # Rafts of lily pads down the river and on the lake, the odd one glowing.
    rafts = []
    for k in range(14):
        a, d = pr.uniform(0, TAU), 0.55 + 0.4 * pr.random()
        rafts.append((224 + 32 * d * math.cos(a), 338 + 9 * d * math.sin(a)))
    for k in range(16):
        z = pr.uniform(156, 312)
        if any(abs(z - lz) < 14 for lz in (176, 224, 272)):
            continue
        rafts.append((dotf.river_x(z) + pr.choice((-1, 1)) * pr.uniform(8, 15), z))
    for px, pz in rafts:
        for j in range(pr.randint(2, 5)):
            put(pr.choice(['lily-pad-a', 'lily-pad-b', 'lily-pad-c', 'lily-pad-d']), px + pr.uniform(-2.5, 2.5),
                pz + pr.uniform(-2.5, 2.5), scale=pr.uniform(1.4, 2.8), elevation=dotf.SURFACE + 0.03,
                heightMode='absolute', tint='#6f9c94')
        if pr.random() < 0.4:
            put('glow-lily-pads', px, pz, scale=pr.uniform(2.2, 3.2), elevation=dotf.SURFACE + 0.04,
                heightMode='absolute', tint='#a8e8dc')


RAMPS_W = [[96, 164], [128, 224], [96, 284]]


def base_paths(side):
    """The base's ways from its Heart: to each ramp, the fountain, the shop and the tavern."""
    f = (lambda p: p) if side == 'west' else (lambda p: [SIZE - p[0], p[1]])
    heart = f(dotf.HEART)
    ends = RAMPS_W + [dotf.FOUNTAIN, dotf.SHOP, dotf.TAVERN]
    return heart, [[heart, f(e)] for e in ends]


def bases():
    """Braziers round each Heart and at its ramps' tops, its side's lanterns along its ways,
    giant mushrooms along its back rim."""
    br = random.Random(91)
    for side in ('west', 'east'):
        f = (lambda p: p) if side == 'west' else (lambda p: [SIZE - p[0], p[1]])
        heart, ways = base_paths(side)
        for dx, dz in ((-9, -10), (9, -10), (-9, 10), (9, 10)):
            put('scenery.ancient.spirit-brazier', heart[0] + dx, heart[1] + dz, scale=1.6)
        lamp = 'scenery.glass-road.camp-lantern' if side == 'west' else 'scenery.glass-road.glass-lamp'
        for (a, b) in ways[:3]:
            d = math.hypot(b[0] - a[0], b[1] - a[1])
            tx, tz = (b[0] - a[0]) / d, (b[1] - a[1]) / d
            # Braziers flank the ramp's top; lanterns stand along the way every 16 m.
            top = [b[0] - tx * 12, b[1] - tz * 12]
            for side_k in (-1, 1):
                put('scenery.ancient.spirit-brazier', top[0] - tz * 9 * side_k, top[1] + tx * 9 * side_k, scale=1.6)
            s_ = 20.0
            k = 0
            while s_ < d - 18:
                x, z = a[0] + tx * s_, a[1] + tz * s_
                o = 1 if k % 2 == 0 else -1
                put(lamp, x - tz * 5 * o, z + tx * 5 * o, yaw=math.atan2(tx, tz) + (math.pi / 2) * o, scale=1.0)
                s_ += 16
                k += 1
        for p in ([36, 190], [33, 236], [42, 268], [50, 176]):
            q = f(p)
            put(br.choice(['scenery.mega-mushroom', 'scenery.woodland-mushroom-cluster']), q[0], q[1],
                scale=br.uniform(0.9, 1.2))


def paint(c, ground):
    pr = random.Random(77)
    def dab(layer, points, r, s, falloff=0.9, grain=0.5):
        c.call('map_paint', map=M, layer=layer, points=[[round(x, 2), round(z, 2)] for x, z in points],
               radius=round(r, 2), strength=round(min(1.0, s), 3), falloff=falloff, noise=grain)
    step = 24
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
            if moss > 0.5:
                dab(MOSS, [(x, z)], pr.uniform(18, 28), 0.25 + 1.2 * (moss - 0.5), falloff=1.0, grain=0.15)
    # The lanes: trodden earth down the middle, pebbles at their heart.
    for lane in LANES:
        dab(EARTH, lane, 9, 0.45, falloff=1.0, grain=0.25)
        dab(EARTH, lane, 5.5, 0.8, falloff=0.8, grain=0.15)
        dab(PEBBLES, lane, 2.5, 0.35, falloff=0.8, grain=0.4)
    for way in WAYS:
        dab(EARTH, way, 3.5, 0.6, falloff=0.8, grain=0.2)
    # The bases: a paved yard round the Heart, worn ways out to the ramps and buildings.
    for side in ('west', 'east'):
        heart, ways = base_paths(side)
        dab(STONE, [heart], 24, 0.6, falloff=1.0, grain=0.4)
        dab(PAVING, [heart], 14, 0.85, falloff=0.6, grain=0.3)
        for way in ways:
            dab(EARTH, way, 4.5, 0.75, falloff=0.8, grain=0.2)
            dab(PAVING, way, 2.2, 0.6, falloff=0.7, grain=0.3)
    for h in CAMP_HOMES:
        dab(LITTER, [h], 9, 0.5, falloff=1.0, grain=0.3)
    print('painted')


BASE_WAYS = [w for side in ('west', 'east') for w in base_paths(side)[1]]


def grass(c):
    ground = Ground(PACKAGE)
    span = SIZE + 32
    raw = open(os.path.join(PACKAGE, 'terrain', 'paint.grid'), 'rb').read()
    paint_grid = zlib.decompress(raw[16:])
    side = span * 2 + 1
    slices = len(paint_grid) // (side * side)
    def painted(x, z):
        i, j = int(round(2 * (x + 16))), int(round(2 * (z + 16)))
        k = j * side + i
        weights = [paint_grid[n * side * side + k] for n in range(slices)]
        return sum(weights) / 255.0, (weights[MOSS - 1] if MOSS <= slices else 0) / 255.0
    cells = bytearray(span * span)
    for gz in range(span):
        for gx in range(span):
            x, z = gx - 16 + 0.5, gz - 16 + 0.5
            if ground.depth(x, z) > 0 or ground.wet(x, z) or near_line(x, z, LANES, 7.0) \
                    or near_line(x, z, BASE_WAYS, 4.0):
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
    c.call('edit', label='Defense of the Forest: grass', commands=[
        {'op': 'grid', 'document': D.replace('map.json', 'terrain/grass-cover.grid'), 'element': 'u8',
         'width': span, 'height': span, 'bytes': base64.b64encode(bytes(cells)).decode()}])


def dress(c):
    c.call('save', force=True)
    ground = Ground(PACKAGE)
    c.call('edit', label='Clear the scenery', commands=[{'op': 'set', 'document': SC, 'pointer': '/objects',
                                                         'value': []}])
    frame(c, ground)
    edges(c)
    clumps(c, ground)
    paint(c, ground)
    places()
    bases()
    trees(ground)
    jungle_trees(ground)
    objects = c.call('read_document', document=SC)['value']['objects']
    print(len(objects), 'scattered and patched,', len(SCENERY), 'placed')
    weather(objects + SCENERY)
    objects = camera_safe(objects, ground)
    placed = camera_safe(SCENERY, ground)
    c.call('edit', label='Defense of the Forest: dressing', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': objects + placed}])
    c.call('save', force=True)
    grass(c)
    c.call('save', force=True)


if __name__ == '__main__':
    dress(mcp.Client())
