"""Authors Silver Lake, a four-player skirmish map in the Enchanted Forest (D194), through
the editor's MCP tools, so everything it makes is ordinary editable content: blocks,
outlines, rivers, ramps, bases, camps, paint, patches, scatter and placed scenery.

The map (480 cells, x east, z south, playable 32–448; mirrored left–right and top–bottom,
so the four corners play alike):
- each main on a high plateau (level 3) in a corner, its ramp falling to its natural on a
  lower plateau (level 2) along the west or east edge, whose ramp falls to the lowland;
- the lowland (level 1) round the Silver Lake in the middle, an island with the oldest
  tree of the forest at its heart, a ring of shallows round its deep water;
- two rivers feeding the lake from the north and south edges, each crossed by two fords;
- a third base per player on the lowland by its river, and two rich contested bases on
  the lake's west and east shores;
- Nectar at every base (4 mains, 4 naturals, 4 thirds, 2 contested: 14), Substance never in
  a main (4 naturals, 4 thirds, 2 at each contested base: 12).

Run with your own server up (`CANOPY_MCP_PORT=7461 ./target/release/canopy mcp --data "$PWD"`,
the same variable for this client): `CANOPY_MCP_PORT=7461 python3 tools/maps/silver_lake.py`.
It removes and recreates the map. `--terrain` stops after the ground and saves a picture
(PICTURE). Placement is seeded: a rebuild gives the same map."""
import json, math, os, random, shutil, struct, sys, time, zlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'silver-lake'
NAME = 'Silver Lake'
SIZE = 480
B = 32                    # the frame round the playable square
C = SIZE / 2
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PACKAGE = os.path.join(ROOT, 'base', 'maps', 'skirmish', M + '.utcm')
D = f'maps/skirmish/{M}.utcm/map.json'
SC = f'maps/skirmish/{M}.utcm/scenery.json'
PK = f'maps/skirmish/{M}.utcm/package.json'
TAU = math.tau
rng = random.Random(7)

# ---------------------------------------------------------------------------------------
# Geometry: the north-west quarter is authored; the others are its mirrors.


def mx(p):
    return [SIZE - p[0], p[1]]


def mz(p):
    return [p[0], SIZE - p[1]]


def four(p):
    """A point in the four quarters: NW, NE, SW, SE."""
    return [list(p), mx(p), mz(p), mx(mz(p))]


def four_lines(points):
    return [[list(p) for p in points], [mx(p) for p in points], [mz(p) for p in points],
            [mx(mz(p)) for p in points]]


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


# The north-west quarter's places.
MAIN = (88, 86)           # the main plateau's middle (level 3)
MAIN_HALL = (84, 80)
NATURAL = (80, 190)       # the natural's plateau (level 2)
NATURAL_HALL = (72, 196)
THIRD_HALL = (180, 96)    # on the lowland by the north river
SHORE_HALL = (128, 240)   # the contested base on the lake's west shore (and its mirror east)
LAKE_SHALLOW, LAKE_DEEP, ISLAND = 62, 50, 15
SURFACE = 2.55            # the water's surface, metres (the lowland stands at 3)

# Roads, as strokes in the NW quarter (mirrored).
ROADS = [
    [[84, 96], [96, 120], [104, 142], [96, 164], [84, 184]],              # main down to the natural
    [[84, 200], [104, 206], [124, 204], [146, 200], [164, 190], [190, 176]],  # natural out to the lake
    [[146, 200], [140, 222], [134, 240]],                                  # to the west shore
    [[164, 190], [168, 160], [176, 132], [184, 112]],                      # to the third
    [[190, 104], [212, 92], [240, 86]],                                    # the third to the north ford
    [[196, 176], [214, 160], [240, 150]],                                  # to the south ford
]


def playable_edge():
    """The playable ground's wandering edge: the square 40–440, wandering 0–8 cells in."""
    edge = []
    n = 96
    for k in range(n):
        side, u = divmod(k / n * 4, 1)
        a, b = 40, SIZE - 40
        p = [[a + (b - a) * u, a], [b, a + (b - a) * u], [b - (b - a) * u, b], [a, b - (b - a) * u]][int(side)]
        inward = 4 + 4 * math.sin(k * 0.9 + 1.3) * math.cos(k * 0.37)
        dx, dz = C - p[0], C - p[1]
        d = math.hypot(dx, dz)
        edge.append([round(p[0] + dx / d * inward, 2), round(p[1] + dz / d * inward, 2)])
    return edge


# Forest pockets on the lowland (NW, mirrored): between the two naturals along the edge, and
# two woods on the north edge either side of the third.
POCKETS = [
    blob(52, 240, 26, squash=0.7, seed=1, wobble=0.12),
    blob(168, 52, 14, squash=0.6, seed=2, wobble=0.15),
    blob(196, 40, 16, squash=0.55, seed=3, wobble=0.12),
]
NATURAL_PLATEAU = blob(82, 180, 48, squash=1.0, seed=4, wobble=0.06)
MAIN_PLATEAU = blob(*MAIN, 50, squash=1.0, seed=5, wobble=0.06)
TALL_ROCK = blob(152, 158, 9, seed=6, wobble=0.18)
LOW_ROCK = blob(204, 132, 7, seed=7, wobble=0.2, squash=0.8)
SHALLOWS = blob(C, C, LAKE_SHALLOW, n=48, seed=8, wobble=0.12)
DEEP = blob(C, C, LAKE_DEEP, n=40, seed=9, wobble=0.15)
# The lake's bed in steps: two deep pools in the mid water, sandbars and low islets.
POOLS = [blob(C - 16, C - 12, 24, n=24, seed=12, wobble=0.2), blob(C + 18, C + 14, 22, n=24, seed=13, wobble=0.2)]
SANDBARS = [blob(C - 30, C - 24, 6, n=14, seed=14, wobble=0.25, squash=0.6, turn=0.8)]
ISLETS = [blob(C - 38, C + 10, 4.5, n=12, seed=15, wobble=0.25)]
ISLAND_EDGE = blob(C, C, ISLAND, n=24, seed=10, wobble=0.18)
RIVER = [[C, -14], [C, 40], [C, 72], [C, 86], [C, 98], [C, 128], [C, 142], [C, 154], [C, 184]]
RIVER = [[p[0] + (6 * math.sin(i * 1.1) if 0 < i < len(RIVER) - 1 else 0), p[1]] for i, p in enumerate(RIVER)]
FORDS = [86, 154]
# Gentle hills (x, z, radius, height), the north-west quarter's.
HILLS = [(198, 56, 22, 1.6), (214, 198, 18, 1.2), (150, 64, 16, 1.3), (52, 148, 14, 1.0), (176, 230, 14, 0.9)]   # z of the north river's fords (the south river's mirrored)


def terrain(c):
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)

    call('map_blocks', op='flat')
    # Forest floor everywhere; the playable ground opened inside a wandering edge.
    call('map_blocks', op='paint', **{'from': [-15.9, -15.9]}, to=[SIZE + 15.9, SIZE + 15.9], kind='wall')
    call('map_blocks', op='paint', points=playable_edge(), fill=True, kind='ground')
    for pocket in POCKETS:
        for q in four_lines(pocket):
            call('map_blocks', op='paint', points=q, fill=True, kind='wall')

    # Plateaus as outlines: the naturals (level 2) under the mains (level 3).
    for q in four_lines(NATURAL_PLATEAU):
        call('map_outlines', op='create', points=q, level=2, kind='ground')
    mains = []
    for q in four_lines(MAIN_PLATEAU):
        mains.append(call('map_outlines', op='create', points=q, level=3, kind='ground')['id'])
    # Rock formations on the lowland: a tall rock between each natural's ramp and its
    # third, and a low one by each river mouth.
    for shape in (TALL_ROCK, LOW_ROCK):
        for q in four_lines(shape):
            call('map_blocks', op='fill', points=q, kind='rock')

    # The lake: shallows round deep water, an island at its heart.
    call('map_outlines', op='create', points=SHALLOWS, level=1, kind='water', surface=SURFACE, depth=0.4)
    call('map_outlines', op='create', points=DEEP, level=1, kind='water', surface=SURFACE, depth=1.6)
    for pool in POOLS:
        call('map_outlines', op='create', points=pool, level=1, kind='water', surface=SURFACE, depth=4.5)
    for bar in SANDBARS:
        for q in four_lines(bar):
            call('map_outlines', op='create', points=q, level=1, kind='water', surface=SURFACE, depth=0.3)
    for islet in ISLETS:
        for q in four_lines(islet):
            call('map_outlines', op='create', points=q, level=1, kind='ground')
    # The island: a rock one level over the water, the oldest tree on it.
    call('map_outlines', op='create', points=ISLAND_EDGE, level=2, kind='ground')
    # Rivers from the north and south edges into the lake, each crossed by two fords.
    widths = [20, 18, 20, 22, 20, 18, 20, 22, 20]
    depths = [1.6, 1.6, 1.4, 0.35, 1.4, 1.6, 1.4, 0.35, 1.6]
    surfaces = [2.8, 2.75, 2.7, 2.68, 2.66, 2.62, 2.6, 2.58, SURFACE]
    for points in (RIVER, [mz(p) for p in RIVER]):
        call('map_rivers', op='create', points=points, width=widths, depth=depths, surface=surfaces)

    # Ramps: each main down to its natural, each natural down to the lowland.
    for (mid, nat) in zip(mains, four([94, 136])):
        call('map_outlines', op='add_ramp', id=mid, at=nat, width=14, length=10, edges='natural')
    outlines = call('map_outlines', op='list')
    naturals = [o['id'] for o in outlines['outlines'] if o.get('level') == 2 and o.get('kind') == 'ground']
    for nid, at in zip(naturals, four([124, 204])):
        call('map_outlines', op='add_ramp', id=nid, at=at, width=16, length=10, edges='natural')

    # Gentle hills on the lowland and the naturals: rolling ground, never a wall.
    for i, (cx, cz, r, h) in enumerate(HILLS):
        for q in four_lines(blob(cx, cz, r, n=10, wobble=0.15, seed=30 + i)):
            call('map_hills', op='create', points=q, height=h, falloff=r * 0.8)


def entities(c):
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)

    # Each base's fruit on the side towards the lake, the same in every quarter.
    turns = {'NW': {'main': 'se', 'natural': 'e', 'third': 'se'}, 'NE': {'main': 'sw', 'natural': 'w', 'third': 'sw'},
             'SW': {'main': 'ne', 'natural': 'e', 'third': 'ne'}, 'SE': {'main': 'nw', 'natural': 'w', 'third': 'nw'}}
    quarters = ['NW', 'NE', 'SW', 'SE']
    for player, (q, at) in enumerate(zip(quarters, four(MAIN_HALL)), 1):
        call('map_place', kind='main-base', x=at[0], z=at[1], player=player, turn=turns[q]['main'])
    for kind, hall in (('natural', NATURAL_HALL), ('third', THIRD_HALL)):
        for q, at in zip(quarters, four(hall)):
            call('map_place', kind='expansion', x=at[0], z=at[1], turn=turns[q][kind])
    call('map_place', kind='expansion', x=SHORE_HALL[0], z=SHORE_HALL[1], turn='e')
    call('map_place', kind='expansion', x=mx(SHORE_HALL)[0], z=SHORE_HALL[1], turn='w')
    camps = [([156, 124], 'easy'), ([182, 184], 'medium')]
    for at, tier in camps:
        for p in four(at):
            call('map_place', kind='camp', x=p[0], z=p[1], tier=tier)
    for p in (HARD_CAMP, mx(HARD_CAMP)):
        call('map_place', kind='camp', x=p[0], z=p[1], tier='hard')
    # Substance: entities on the building lattice (an 8 × 8 deposit's middle at 4k + 3.5,
    # so its mirror is SIZE − x − 1).
    entities = c.call('read_document', document=D)['value'].get('entities', [])
    for i, (x, z) in enumerate(deposits()):
        entities.append({'definition': 'building.neutral.corrupted-root', 'id': f'substance.{i + 1}',
                         'owner': 'none', 'position': {'x': x, 'y': z}, 'rotation': 0.0,
                         'initialState': {'construction': 'complete'}})
    c.call('edit', label='Silver Lake: Substance deposits', commands=[
        {'op': 'set', 'document': D, 'pointer': '/entities', 'value': entities}])


HARD_CAMP = [164, 226]
# Substance deposits: one at each natural and third, two at each shore base. Never in a
# main (D167).
DEPOSITS = [(51.5, 175.5), (159.5, 99.5)]
SHORE_DEPOSITS = [(139.5, 211.5), (139.5, 267.5)]


def lattice_mirror(p, x=False, z=False):
    return [SIZE - p[0] - 1 if x else p[0], SIZE - p[1] - 1 if z else p[1]]


def deposits():
    out = []
    for d in DEPOSITS:
        out += [list(d), lattice_mirror(d, x=True), lattice_mirror(d, z=True), lattice_mirror(d, x=True, z=True)]
    for d in SHORE_DEPOSITS:
        out += [list(d), lattice_mirror(d, x=True)]
    return out


# ---------------------------------------------------------------------------------------
# Dressing. Everything below is ordinary content: paint strokes, patches (one object each),
# scatter strokes and placed scenery, editable in the editor afterwards.


class Ground:
    """The saved map's closed ground and heights, to place by: every cell's distance (in
    cells) to the nearest open cell, and to the nearest closed one."""

    def __init__(self, package):
        def grid(name):
            raw = open(os.path.join(package, 'terrain', name), 'rb').read()
            w, h = struct.unpack('<II', raw[8:16])
            data = zlib.decompress(raw[16:])
            return w, h, raw, data

        w, h, raw, closed = grid('blocked.grid')
        self.w, self.h = w, h
        self.closed = [closed[i] != 0 for i in range(w * h)]
        self.into = self._distance([not c for c in self.closed])   # cells into the closed
        self.out = self._distance(self.closed)                      # cells out from it
        hw, hh, raw, data = grid('heights.grid')
        n = hw * hh
        if raw[7] & 1:
            data = bytes(data[(i % 4) * n + i // 4] for i in range(n * 4))
        self.hw = hw
        self.heights = struct.unpack('<%df' % n, data)
        ww, wh, raw, data = grid('water-heights.grid')
        n = ww * wh
        if raw[7] & 1:
            data = bytes(data[(i % 4) * n + i // 4] for i in range(n * 4))
        self.water = struct.unpack('<%df' % n, data)

    def _distance(self, seeds):
        w, h = self.w, self.h
        big = 10 ** 6
        d = [0 if seeds[i] else big for i in range(w * h)]
        for z in range(h):
            for x in range(w):
                i = z * w + x
                if d[i]:
                    if x > 0: d[i] = min(d[i], d[i - 1] + 3)
                    if z > 0:
                        d[i] = min(d[i], d[i - w] + 3)
                        if x > 0: d[i] = min(d[i], d[i - w - 1] + 4)
                        if x < w - 1: d[i] = min(d[i], d[i - w + 1] + 4)
        for z in range(h - 1, -1, -1):
            for x in range(w - 1, -1, -1):
                i = z * w + x
                if d[i]:
                    if x < w - 1: d[i] = min(d[i], d[i + 1] + 3)
                    if z < h - 1:
                        d[i] = min(d[i], d[i + w] + 3)
                        if x < w - 1: d[i] = min(d[i], d[i + w + 1] + 4)
                        if x > 0: d[i] = min(d[i], d[i + w - 1] + 4)
        return [v / 3 for v in d]

    def _at(self, values, x, z, default):
        gx, gz = int(math.floor(x)) + 16, int(math.floor(z)) + 16
        if not (0 <= gx < self.w and 0 <= gz < self.h):
            return default
        return values[gz * self.w + gx]

    def depth(self, x, z):
        """Cells into closed ground (0 on open ground)."""
        return self._at(self.into, x, z, 99)

    def clear(self, x, z):
        """Cells from the nearest closed ground (0 on closed ground)."""
        return self._at(self.out, x, z, 0)

    def height(self, x, z):
        gx, gz = int(round(x)) + 16, int(round(z)) + 16
        return self.heights[gz * self.hw + gx]

    def wet(self, x, z):
        gx, gz = int(round(x)) + 16, int(round(z)) + 16
        return self.water[gz * self.hw + gx] > self.heights[gz * self.hw + gx] + 0.05


SCENERY = []
PLACED = []   # (x, z, radius)
drng = random.Random(19)


def put(asset, x, z, yaw=None, scale=1.0, set='ancient', **extra):
    o = {'id': f'dress.{len(SCENERY)}', 'asset': f'scenery.{set}.' + asset, 'x': round(x, 2), 'z': round(z, 2),
         'yaw': round(drng.uniform(0, TAU) if yaw is None else yaw, 3), 'scale': round(scale, 3)}
    o.update(extra)
    SCENERY.append(o)


def free(x, z, r):
    return all(math.hypot(px - x, pz - z) >= r + pr for px, pz, pr in PLACED)


def keep(x, z, r):
    PLACED.append((x, z, r))


def halls():
    return four(MAIN_HALL) + four(NATURAL_HALL) + four(THIRD_HALL) + [list(SHORE_HALL), mx(SHORE_HALL)]


def near_base(x, z, r=22):
    return any(math.hypot(x - hx, z - hz) < r for hx, hz in halls())


def ruins_ring(cx, cz, r, count, seed, scale=3.0, broken=0.4, start=0.0, arc=TAU):
    """Old columns round a middle, some fallen to stumps."""
    rr = random.Random(seed)
    for k in range(count):
        a = start + k * arc / count + rr.uniform(-0.12, 0.12)
        x, z = cx + r * math.cos(a), cz + r * math.sin(a)
        if rr.random() < broken:
            put('column-base-01', x, z, scale=scale * rr.uniform(0.9, 1.1))
        else:
            put(rr.choice(['column-01', 'column-02', 'column-03', 'column-04', 'column-03-v0', 'column-04-v1']),
                x, z, scale=scale * rr.uniform(0.9, 1.15))
        keep(x, z, 2.5)


def _hash(ix, iz, seed):
    h = (ix * 374761393 + iz * 668265263 + seed * 2246822519) & 0xffffffff
    h = ((h ^ (h >> 13)) * 1274126177) & 0xffffffff
    return ((h ^ (h >> 16)) & 0xffff) / 65535.0


def noise(x, z, seed, scale):
    """Smooth value noise in 0–1, a few octaves, features about `scale` metres across."""
    total, amp, f = 0.0, 0.5, 1.0 / scale
    for o in range(4):
        u, v = x * f, z * f
        ix, iz = math.floor(u), math.floor(v)
        fx, fz = u - ix, v - iz
        sx, sz = fx * fx * (3 - 2 * fx), fz * fz * (3 - 2 * fz)
        a, b = _hash(ix, iz, seed + 31 * o), _hash(ix + 1, iz, seed + 31 * o)
        c, d = _hash(ix, iz + 1, seed + 31 * o), _hash(ix + 1, iz + 1, seed + 31 * o)
        total += amp * (a + (b - a) * sx + (c - a) * sz + (a - b - c + d) * sx * sz)
        amp, f = amp * 0.5, f * 2.03
    return total / 0.9375


ROAD_LINES = [q for road in ROADS for q in four_lines(road)]


def road_near(x, z, r):
    for line in ROAD_LINES:
        for (ax, az), (bx, bz) in zip(line, line[1:]):
            dx, dz = bx - ax, bz - az
            t = max(0.0, min(1.0, ((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz)))
            if math.hypot(x - ax - t * dx, z - az - t * dz) < r:
                return True
    return False


# Soils (the biome's ground layers, `map_paint op=list`).
EARTH, STONE, MOSS, LITTER, PEBBLES, PAVING = 1, 2, 4, 6, 7, 8


def paint_ground(c, ground):
    """The Ground brush over the whole map: broad drifts of moss over the grass, leaf
    litter under and out of the forest, worn earth and pebbles here and there, then the
    features on top: earth roads, paved plazas and fords, pebbles on the banks and at the
    cliffs' feet, stone under the rocks. Paint is only seen, so the drifts follow noise
    over the whole map rather than the quarters' mirror."""
    pr = random.Random(77)
    count = 0

    def dab(layer, points, r, s, falloff=0.9, grain=0.5):
        nonlocal count
        count += 1
        c.call('map_paint', map=M, layer=layer, points=[[round(x, 2), round(z, 2)] for x, z in points],
               radius=round(r, 2), strength=round(min(1.0, s), 3), falloff=falloff, noise=grain)

    # Broad, soft strokes: big radii, the whole radius fading, little speckle.
    step = 20
    for gz in range(-1, SIZE // step + 2):
        for gx in range(-1, SIZE // step + 2):
            x, z = gx * step + pr.uniform(-7, 7), gz * step + pr.uniform(-7, 7)
            if not (-12 < x < SIZE + 12 and -12 < z < SIZE + 12) or ground.wet(x, z):
                continue
            moss, earth = noise(x, z, 1, 110), noise(x, z, 2, 70)
            litter, pebble = noise(x, z, 3, 80), noise(x, z, 4, 60)
            if ground.depth(x, z) >= 1:
                dab(LITTER, [(x, z)], pr.uniform(20, 30), 0.45 + 0.4 * litter, falloff=1.0, grain=0.2)
                if moss > 0.55:
                    dab(MOSS, [(x, z)], pr.uniform(16, 24), 0.45, falloff=1.0, grain=0.2)
                continue
            if ground.clear(x, z) < 10:
                dab(LITTER, [(x, z)], pr.uniform(14, 20), 0.2 + 0.4 * litter, falloff=1.0, grain=0.25)
            if moss > 0.55:
                dab(MOSS, [(x, z)], pr.uniform(18, 32), 0.25 + 1.6 * (moss - 0.55), falloff=1.0, grain=0.15)
            if earth > 0.62 and not near_base(x, z, 18):
                dab(EARTH, [(x, z)], pr.uniform(12, 20), 0.2 + 1.0 * (earth - 0.62), falloff=1.0, grain=0.25)
            if pebble > 0.68:
                dab(PEBBLES, [(x, z)], pr.uniform(10, 16), 0.3, falloff=1.0, grain=0.3)

    # Features, mirrored with the ground they follow.
    for shape in (MAIN_PLATEAU, NATURAL_PLATEAU):
        for q in four_lines(shape):
            dab(PEBBLES, q + [q[0]], 7, 0.45, falloff=1.0, grain=0.3)
            dab(LITTER, q + [q[0]], 14, 0.25, falloff=1.0, grain=0.25)
    for shape in (TALL_ROCK, LOW_ROCK):
        for q in four_lines(shape):
            cx, cz = sum(p[0] for p in q) / len(q), sum(p[1] for p in q) / len(q)
            dab(STONE, [(cx, cz)], 16, 0.7, falloff=1.0, grain=0.25)
            dab(PEBBLES, [(cx, cz)], 26, 0.35, falloff=1.0, grain=0.3)
    dab(PEBBLES, SHALLOWS + [SHALLOWS[0]], 8, 0.5, falloff=1.0, grain=0.25)
    dab(MOSS, SHALLOWS + [SHALLOWS[0]], 16, 0.35, falloff=1.0, grain=0.2)
    for river in (RIVER, [mz(p) for p in RIVER]):
        for side in (-12, 12):
            dab(PEBBLES, [(p[0] + side, p[1]) for p in river], 7, 0.5, falloff=1.0, grain=0.25)
            dab(MOSS, [(p[0] + 1.6 * side, p[1]) for p in river], 12, 0.35, falloff=1.0, grain=0.2)
    for road in ROADS:
        for q in four_lines(road):
            dab(EARTH, q, 8, 0.4, falloff=1.0, grain=0.25)
            dab(EARTH, q, 4.5, 0.75, falloff=0.8, grain=0.15)
    for at in halls():
        dab(EARTH, [at], 22, 0.35, falloff=1.0, grain=0.2)
        dab(STONE, [at], 12, 0.35, falloff=1.0, grain=0.2)
    # The old paved ways: the shore bases' plazas, the fords and the island.
    for cx in (SHORE_HALL[0], mx(SHORE_HALL)[0]):
        dab(PAVING, [(cx, SHORE_HALL[1])], 20, 0.75, falloff=0.6, grain=0.45)
    for z in FORDS:
        for zz in (z, SIZE - z):
            dab(PAVING, [(C - 30, zz), (C - 12, zz)], 6, 0.75, falloff=0.6, grain=0.45)
            dab(PAVING, [(C + 12, zz), (C + 30, zz)], 6, 0.75, falloff=0.6, grain=0.45)
    dab(PAVING, [(C, C)], 12, 0.6, falloff=0.7, grain=0.5)
    print(count, 'paint strokes')


RAMPS = four([94, 136]) + four([124, 204])
CLIFFS = [q + [q[0]] for shape in (MAIN_PLATEAU, NATURAL_PLATEAU) for q in four_lines(shape)]


def near_line(x, z, lines, r):
    for line in lines:
        for (ax, az), (bx, bz) in zip(line, line[1:]):
            dx, dz = bx - ax, bz - az
            t = max(0.0, min(1.0, ((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz)))
            if math.hypot(x - ax - t * dx, z - az - t * dz) < r:
                return True
    return False


def clumps(c, ground):
    """Doodads crowd the edges, the play keeps its open ground: dense clumps of ferns, rocks,
    mushrooms and fallen trunks along the forest's edge, the cliffs and the water, none
    out in the open, on the roads, ramps, bases or camps."""
    cr = random.Random(55)
    busy = [list(p) for p in DEPOSITS + SHORE_DEPOSITS] + [[156, 124], [182, 184], HARD_CAMP, [94, 136], [124, 204]]
    made = 0

    def scatter(set_id, q, r, density, scale=None):
        extra = {'scale': scale} if scale else {}
        c.call('map_scatter', map=M, op='scatter', set=set_id, points=[q], radius=r, density=density,
               seed=cr.randint(1, 10 ** 6), **extra)

    step = 5
    for gz in range(3, int(C // step) + 1):
        for gx in range(3, int(C // step) + 1):
            x, z = gx * step + cr.uniform(-2.5, 2.5), gz * step + cr.uniform(-2.5, 2.5)
            if x > C - 6 and z > C - 6:
                continue
            if ground.depth(x, z) > 0 or ground.wet(x, z):
                continue
            water = any(ground.wet(x + dx, z + dz) for dx in (-7, 0, 7) for dz in (-7, 0, 7))
            edge = ground.clear(x, z) <= 6 or water or near_line(x, z, CLIFFS, 6)
            if not edge or cr.random() < 0.25:
                continue
            if near_base(x, z, 24) or road_near(x, z, 6) or any(math.hypot(x - a, z - b) < 13 for a, b in busy) \
                    or any(math.hypot(x - a, z - b) < 18 for a, b in RAMPS):
                continue
            pick = cr.random() * (0.6 if water else 1.0)   # the water's edge: ferns, flowers, rubble
            for q in four([x, z]):
                if pick < 0.36:
                    scatter('scatter.ancient-ferns', q, cr.uniform(4, 7), 0.6, [3.0, 5.5])
                elif pick < 0.46:
                    scatter('scatter.ancient-flowers', q, cr.uniform(4, 6), 0.45, [4.0, 6.5])
                elif pick < 0.58:
                    scatter('scatter.ancient-rubble', q, cr.uniform(3, 5), 0.5, [2.0, 3.5])
                elif pick < 0.70:
                    for k in range(cr.randint(3, 7)):
                        a, d = cr.uniform(0, TAU), cr.uniform(0, 3.5)
                        put(cr.choice(['mushrooms-01-01', 'mushrooms-01-02', 'mushrooms-01-03', 'mushrooms-02-01',
                                       'mushrooms-02-02', 'mushrooms-03-01', 'mushrooms-03-02', 'mushrooms-03-03']),
                            q[0] + d * math.cos(a), q[1] + d * math.sin(a), scale=cr.uniform(4, 8))
                elif pick < 0.78:
                    put(cr.choice(['treetrunk-01', 'treetrunk-02', 'treetrunk-03', 'treetrunk-04', 'treetrunk-05']),
                        q[0], q[1], scale=cr.uniform(3, 4.5))
                    scatter('scatter.ancient-ferns', q, 5, 0.3)
                elif pick < 0.84:
                    for k in range(cr.randint(2, 4)):
                        a, d = cr.uniform(0, TAU), cr.uniform(0, 3)
                        put(cr.choice(['glow-mushrooms', 'glow-mushrooms', 'glow-mushrooms-tall']),
                            q[0] + d * math.cos(a), q[1] + d * math.sin(a), scale=cr.uniform(7, 11))
                elif pick < 0.89:
                    put(cr.choice(['column-base-01', 'column-03-v0', 'column-04-v1']), q[0], q[1],
                        scale=cr.uniform(2.6, 3.2))
                    for k in range(cr.randint(2, 4)):
                        a, d = cr.uniform(0, TAU), cr.uniform(2, 4.5)
                        put(cr.choice(['stone-03', 'stone-03-v11', 'stone-04-v1', 'stone-02-v9']),
                            q[0] + d * math.cos(a), q[1] + d * math.sin(a), scale=cr.uniform(1.6, 2.8))
                else:
                    for k in range(cr.randint(2, 4)):
                        a, d = cr.uniform(0, TAU), cr.uniform(0, 4)
                        put(cr.choice(['stone-01', 'stone-02', 'stone-04', 'stone-06', 'stone-01-v13']),
                            q[0] + d * math.cos(a), q[1] + d * math.sin(a), scale=cr.uniform(2.2, 4.5))
                    scatter('scatter.ancient-ferns', q, 5, 0.35)
            made += 1
    print(made, 'clumps a quarter')


def cliff_rocks():
    """Big rocks at every cliff's foot and smaller ones in front, a few on its lip, so the
    walls never run on uniform; the ramps left clear."""
    rr = random.Random(23)
    stones_big = ['stone-01', 'stone-02', 'stone-04', 'stone-06', 'stone-02-v9', 'stone-01-v13', 'stone-04-v1',
                  'stone-02-v14', 'stone-05', 'stone-05-v2']
    stones_small = ['stone-03', 'stone-03-v11', 'stone-03-v16', 'stone-03-v20', 'stone-03-v5', 'stone-04-v3',
                    'pebbles-01', 'pebbles-02']
    for shape in (MAIN_PLATEAU, NATURAL_PLATEAU):
        cx = sum(p[0] for p in shape) / len(shape)
        cz = sum(p[1] for p in shape) / len(shape)
        line = shape + [shape[0]]
        samples = []
        for (ax, az), (bx, bz) in zip(line, line[1:]):
            n = max(1, int(math.hypot(bx - ax, bz - az) / 3.5))
            samples += [(ax + (bx - ax) * k / n, az + (bz - az) * k / n) for k in range(n)]
        for x, z in samples:
            d = math.hypot(x - cx, z - cz)
            ox, oz = (x - cx) / d, (z - cz) / d
            picks = []
            if rr.random() < 0.8:
                o = rr.uniform(1.5, 3.0)
                picks.append((rr.choice(stones_big), x + ox * o, z + oz * o, rr.uniform(2.4, 4.4)))
            if rr.random() < 0.6:
                o, side = rr.uniform(5, 8), rr.uniform(-2, 2)
                picks.append((rr.choice(stones_small), x + ox * o - oz * side, z + oz * o + ox * side,
                              rr.uniform(1.4, 2.4)))
            if rr.random() < 0.3:
                o = rr.uniform(-2.5, -1.0)
                picks.append((rr.choice(stones_big), x + ox * o, z + oz * o, rr.uniform(1.8, 3.0)))
            for asset, px, pz, s in picks:
                for q in four([px, pz]):
                    if all(math.hypot(q[0] - a, q[1] - b) > 17 for a, b in RAMPS) and not near_base(q[0], q[1], 24):
                        put(asset, q[0], q[1], scale=s, pitch=round(rr.uniform(-0.15, 0.15), 3))


def lake_rocks():
    """Boulders standing in the lake's water and on its islets, and rocks along its shore,
    some half in the water; the river mouths left open."""
    lr = random.Random(31)
    big = ['stone-01', 'stone-02', 'stone-04', 'stone-06', 'stone-02-v9', 'stone-01-v13', 'stone-05', 'stone-05-v2']
    small = ['stone-03', 'stone-03-v11', 'stone-03-v16', 'stone-03-v20', 'stone-04-v3', 'pebbles-01', 'pebbles-02']
    for cx, cz, n, size in ((C - 42, C - 20, 4, (2.2, 3.6)), (C - 16, C - 46, 3, (1.8, 3.0)), (C - 52, C + 2, 2, (1.5, 2.4))):
        pts = [(cx + lr.uniform(-5, 5), cz + lr.uniform(-5, 5), lr.uniform(*size)) for _ in range(n)]
        for x, z, s in pts:
            for q in four([x, z]):
                put(lr.choice(big), q[0], q[1], scale=s, pitch=round(lr.uniform(-0.2, 0.2), 3))
    for islet in ISLETS:
        cx, cz = sum(p[0] for p in islet) / len(islet), sum(p[1] for p in islet) / len(islet)
        for k in range(4):
            x, z, s = cx + lr.uniform(-2.5, 2.5), cz + lr.uniform(-2.5, 2.5), lr.uniform(1.4, 2.4)
            for q in four([x, z]):
                put(lr.choice(big), q[0], q[1], scale=s)
    line = SHALLOWS + [SHALLOWS[0]]
    for (ax, az), (bx, bz) in zip(line, line[1:]):
        n = max(1, int(math.hypot(bx - ax, bz - az) / 4))
        for k in range(n):
            x, z = ax + (bx - ax) * k / n, az + (bz - az) * k / n
            if abs(x - C) < 18:
                continue    # the river mouths
            d = math.hypot(x - C, z - C)
            ox, oz = (x - C) / d, (z - C) / d
            if lr.random() < 0.45:
                o = lr.uniform(-3, 1.5)
                put(lr.choice(big), x + ox * o, z + oz * o, scale=lr.uniform(0.9, 1.7),
                    pitch=round(lr.uniform(-0.2, 0.2), 3))
            if lr.random() < 0.5:
                o = lr.uniform(-5, 3)
                put(lr.choice(small), x + ox * o, z + oz * o, scale=lr.uniform(0.8, 1.5))


STONE_HEIGHT = {'stone-01': 1.37, 'stone-02': 1.28, 'stone-03': 0.65, 'stone-04': 1.96, 'stone-05': 3.2,
                'stone-06': 2.24}
MOSSY = ['#617269', '#586a61', '#69796f', '#5d6e63', '#6c7c72']


def weather(objects):
    """Every stone sunk into the ground by a share of its own height and tinted with moss,
    every column greyed a little, so no rock sits on the grass like a pebble on a plate."""
    wr = random.Random(47)
    for o in objects:
        name = o['asset'].rsplit('.', 1)[-1]
        base = name[:8]
        if base in STONE_HEIGHT:
            o['elevation'] = round(o.get('elevation', 0) - wr.uniform(0.15, 0.45) * STONE_HEIGHT[base] * o['scale'], 3)
            o['tint'] = wr.choice(MOSSY)
        elif name.startswith('treetrunk') or name.startswith('treeroot'):
            o['tint'] = wr.choice(['#8d9c93', '#97a69b'])
        elif name.startswith('column'):
            o['tint'] = wr.choice(['#b4c7bb', '#a8bdb1'])
            o['elevation'] = round(o.get('elevation', 0) - wr.uniform(0.0, 0.4), 3)


def lake_banks():
    """The waterline dense: big ferns, glowing mushrooms and firefly flowers just ashore,
    roots and old trunks reaching into the water; lily pads gathered along the banks in
    the shallows, some of them glowing; the same along the rivers between their fords."""
    br = random.Random(71)
    ferns = ['plant-01-01', 'plant-01-02', 'plant-02-01', 'plant-04-01', 'plant-04-02', 'plant-09-01', 'plant-12-01']
    pads = ['lily-pad-a', 'lily-pad-b', 'lily-pad-c', 'lily-pad-d']
    logs = ['treeroot-01', 'treeroot-02', 'treeroot-04', 'treetrunk-02', 'treetrunk-04']

    def dress_bank(x, z, ox, oz, water=True):
        roll = br.random()
        if roll < 0.32:
            for k in range(br.randint(2, 3)):
                o = br.uniform(1.0, 4.0)
                put('glow-mushrooms' if br.random() < 0.7 else 'glow-mushrooms-tall', x + ox * o + br.uniform(-1.5, 1.5),
                    z + oz * o + br.uniform(-1.5, 1.5), scale=br.uniform(6, 10))
        elif roll < 0.46:
            o = br.uniform(2, 5)
            put('glow-flowers', x + ox * o, z + oz * o, scale=br.uniform(3.5, 4.5))
        elif roll < 0.56:
            put(br.choice(logs), x - ox * 1.0, z - oz * 1.0, yaw=math.atan2(-ox, -oz) + br.uniform(-0.5, 0.5),
                scale=br.uniform(2.5, 4.0), pitch=round(br.uniform(-0.15, 0.05), 3))
        if br.random() < 0.6:
            o = br.uniform(1.0, 3.5)
            put(br.choice(ferns), x + ox * o, z + oz * o, scale=br.uniform(3.0, 5.0))
        if water and br.random() < 0.3:
            # A raft of pads in the shallows, the odd one glowing.
            o = br.uniform(3, 10)
            px, pz = x - ox * o, z - oz * o
            for k in range(br.randint(2, 5)):
                put(br.choice(pads), px + br.uniform(-2.5, 2.5), pz + br.uniform(-2.5, 2.5), scale=br.uniform(1.4, 2.8),
                    elevation=SURFACE + 0.03, heightMode='absolute', tint='#6f9c94')
            if br.random() < 0.3:
                put('glow-lily-pads', px, pz, scale=br.uniform(2.2, 3.2), elevation=SURFACE + 0.04,
                    heightMode='absolute', tint='#a8e8dc')

    line = SHALLOWS + [SHALLOWS[0]]
    for (ax, az), (bx, bz) in zip(line, line[1:]):
        n = max(1, int(math.hypot(bx - ax, bz - az) / 3.5))
        for k in range(n):
            x, z = ax + (bx - ax) * k / n, az + (bz - az) * k / n
            if abs(x - C) < 18:
                continue
            d = math.hypot(x - C, z - C)
            dress_bank(x, z, (x - C) / d, (z - C) / d)
    for river in (RIVER, [mz(p) for p in RIVER]):
        for (ax, az), (bx, bz) in zip(river, river[1:]):
            n = max(1, int(math.hypot(bx - ax, bz - az) / 5))
            for k in range(n):
                x, z = ax + (bx - ax) * k / n, az + (bz - az) * k / n
                if any(abs(z - f) < 16 for f in FORDS + [SIZE - f for f in FORDS]) or not 40 < z < SIZE - 40 \
                        or abs(z - C) < 70:
                    continue
                for side in (-1, 1):
                    dress_bank(x + side * 13, z, side, 0, water=False)


def giants():
    """The oldest trees of the forest (megapieces, D227): trunks rising out of the frame past
    the camera, their mossy buttress roots spreading towards the playable edge."""
    for x, z, s, yaw in ((16, 18, 1.05, 2.4), (122, 8, 0.95, 0.4), (8, 148, 1.0, 1.9)):
        for q, turn in zip(four([x, z]), (0, 1.3, 2.6, 3.9)):
            put('ancient-trunk', q[0], q[1], yaw=yaw + turn, scale=s, set='mega')


# A megapiece arrangement (D227) by each main, on the border and its cliff: an ancient
# trunk, glowing mushrooms at its foot, an acorn and its cup on the rim, a fallen leaf with
# dew on it. Mirrored to every corner. (piece, x, z, yaw, scale, clearing radius, elevation)
MEGA_CORNER = [
    ('ancient-trunk', 20, 84, 0.3, 1.0, 24, 0),
    ('glow-toadstool', 28, 106, 0.4, 1.0, 8, 0),
    ('glow-mushroom-bent', 21, 118, 2.2, 1.0, 5, 0),
    ('glow-mushrooms', 36, 96, 1.0, 1.0, 5, 0),
    ('acorn', 46, 111, 0.5, 1.0, 5, 0),
    ('acorn-cup', 52, 117, 1.8, 1.0, 4, 0),
    ('oak-leaf', 30, 140, 0.6, 1.0, 13, 0),
    ('dew-drop', 33, 138, 0.0, 1.0, 0, 0.9),
    ('dew-bead', 29, 142, 0.0, 1.0, 0, 0.7),
    ('dew-bead', 36, 136, 0.0, 0.8, 0, 0.8),
    ('dew-drop', 27, 136, 0.0, 0.7, 0, 0.8),
    ('dew-bead', 44, 116, 0.0, 1.0, 0, 0),
    ('dew-drop', 49, 121, 0.0, 1.1, 0, 0),
]
# The grove's trees keep this far from the arrangement's trunk and mushrooms, so their crowns
# leave them in view.
MEGA_TREE_ROOM = 34


def mega_corners():
    """The arrangement's pieces in every corner, and the circles they clear."""
    pieces, clear = [], []
    for name, x, z, yaw, s, r, elevation in MEGA_CORNER:
        for q, turn in zip(four([x, z]), (0, 1.3, 2.6, 3.9)):
            extra = {'elevation': elevation} if elevation else {}
            pieces.append((name, q[0], q[1], yaw + turn, s, extra))
            if r:
                clear.append((q[0], q[1], r, name in ('ancient-trunk', 'glow-toadstool')))
    return pieces, clear


def dress(c):
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)

    # --- The forest: groves through the frame and the pockets.
    ring = [[[-16, -16], [SIZE + 16, -16], [SIZE + 16, SIZE + 16], [-16, SIZE + 16]], playable_edge()]
    call('map_patch', op='create', recipe='patch.ancient-grove', outline=ring, seed=3, density=1.8)
    for i, pocket in enumerate(POCKETS):
        for j, q in enumerate(four_lines(pocket)):
            call('map_patch', op='create', recipe='patch.ancient-grove', outline=[q], seed=10 + 4 * i + j,
                 density=1.8)
    # Middle-sized trees crowding the playable ground's edge.
    call('map_scatter', op='scatter', set='scatter.ancient-trees', points=playable_edge() + [playable_edge()[0]],
         radius=9, density=0.3, seed=61)

    # --- Rims, feet and banks.
    seed = 100
    for line in CLIFFS:
        # The stretches between the ramps.
        runs, run = [], []
        for p in line:
            if any(math.hypot(p[0] - a, p[1] - b) < 18 for a, b in RAMPS):
                if len(run) > 1:
                    runs.append(run)
                run = []
            else:
                run.append(p)
        if len(run) > 1:
            runs.append(run)
        for run in runs:
            seed += 1
            call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=run, radius=7, density=0.55,
                 mode='rim', reach=3, seed=seed)
            call('map_scatter', op='scatter', set='scatter.ancient-roots', points=run, radius=8, density=0.14,
                 mode='foot', reach=5, seed=seed + 90)
            call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=run, radius=8, density=0.55,
                 mode='foot', reach=6, seed=seed + 120)
            call('map_scatter', op='scatter', set='scatter.ancient-rubble', points=run, radius=8, density=0.35,
                 mode='foot', reach=5, seed=seed + 140)
            # Megapieces on the rims: acorns, their cups, glowing mushrooms, dew.
            call('map_scatter', op='scatter', set='scatter.mega-rim', points=run, radius=7, density=0.25,
                 mode='rim', reach=3, seed=seed + 160)
    # The mains' backs: trees and ferns along the rims facing the forest, away from the middle.
    for q in four_lines(MAIN_PLATEAU):
        back = [p for p in q if math.hypot(p[0] - C, p[1] - C) > 215]
        if len(back) > 2:
            seed += 1
            call('map_scatter', op='scatter', set='scatter.ancient-trees', points=back, radius=6, density=0.18,
                 mode='rim', reach=4, seed=seed)
            call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=back, radius=8, density=0.35,
                 mode='rim', reach=5, seed=seed + 20)
    # Boulder heaps on the rock: big stones piled over it, ferns and roots round its foot.
    for shape, size in ((TALL_ROCK, (4.5, 7.5)), (LOW_ROCK, (3.5, 6.0))):
        for q in four_lines(shape):
            seed += 1
            cx = sum(p[0] for p in q) / len(q)
            cz = sum(p[1] for p in q) / len(q)
            r = max(math.hypot(p[0] - cx, p[1] - cz) for p in q)
            for k in range(int(r * r / 9) + 3):
                a, d = drng.uniform(0, TAU), r * math.sqrt(drng.random()) * 0.85
                put(drng.choice(['stone-01', 'stone-02', 'stone-04', 'stone-06', 'stone-02-v9', 'stone-01-v13',
                                 'stone-04-v1', 'stone-02-v14']),
                    cx + d * math.cos(a), cz + d * math.sin(a), scale=drng.uniform(*size) * (1.15 - 0.4 * d / r))
            call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=[[cx, cz]], radius=r + 6,
                 density=0.35, seed=seed + 5)
    seed += 1
    call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=SHALLOWS + [SHALLOWS[0]], radius=8,
         density=0.8, mode='bank', reach=7, seed=seed)
    call('map_scatter', op='scatter', set='scatter.ancient-reeds', points=SHALLOWS + [SHALLOWS[0]], radius=6,
         density=0.9, mode='bank', reach=2, seed=seed + 2)
    call('map_scatter', op='scatter', set='scatter.ancient-rubble', points=SHALLOWS + [SHALLOWS[0]], radius=8,
         density=0.25, mode='bank', reach=3, seed=seed + 1)
    call('map_scatter', op='scatter', set='scatter.ancient-flowers', points=SHALLOWS + [SHALLOWS[0]], radius=10,
         density=0.2, mode='bank', reach=7, seed=seed + 3)
    # Drops, a leaf and glowing mushrooms on the lake's banks (megapieces).
    call('map_scatter', op='scatter', set='scatter.mega-bank', points=SHALLOWS + [SHALLOWS[0]], radius=9,
         density=0.2, mode='bank', reach=5, seed=seed + 4)
    for river in (RIVER, [mz(p) for p in RIVER]):
        seed += 2
        call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=river, radius=18, density=0.8,
             mode='bank', reach=7, seed=seed)
        call('map_scatter', op='scatter', set='scatter.ancient-reeds', points=river, radius=14, density=0.85,
             mode='bank', reach=2, seed=seed + 7)
        call('map_scatter', op='scatter', set='scatter.ancient-rubble', points=river, radius=16, density=0.2,
             mode='bank', reach=3, seed=seed + 1)
        call('map_scatter', op='scatter', set='scatter.ancient-roots', points=river, radius=18, density=0.08,
             mode='bank', reach=6, seed=seed + 9)
        call('map_scatter', op='scatter', set='scatter.mega-bank', points=river, radius=12, density=0.2,
             mode='bank', reach=5, seed=seed + 11)
    # Meadows of flowers where nobody fights: along the forest's edge behind the bases.
    for at in ([118, 52], [56, 128]):
        for q in four([at[0], at[1]]):
            seed += 1
            call('map_scatter', op='scatter', set='scatter.ancient-flowers', points=[q], radius=12, density=0.4,
                 seed=seed)

    c.call('save', force=True)
    ground = Ground(PACKAGE)
    paint_ground(c, ground)
    clumps(c, ground)
    cliff_rocks()
    for o in c.call('read_document', document=SC)['value']['objects']:
        keep(o['x'], o['z'], 1.0)

    # --- The giants round the frame.
    giants()
    # --- The lake: the island's ring of ruins round a heap of old stones, braziers at its
    # edge; boulders in the water and on the islets; rocks along the shore, half in it.
    ruins_ring(C, C, 11.5, 9, seed=5, scale=3.2, broken=0.45)
    put('head', C + 6, C - 4, yaw=2.4, scale=2.6)
    for k in range(7):
        a, d = drng.uniform(0, TAU), drng.uniform(0, 5)
        put(drng.choice(['stone-01', 'stone-02', 'stone-04', 'stone-06', 'stone-02-v9']), C - 3 + d * math.cos(a),
            C + 3 + d * math.sin(a), scale=drng.uniform(1.8, 3.0))
    for a in (0.8, 2.4, 4.0, 5.6):
        put('spirit-brazier', C + 13 * math.cos(a), C + 13 * math.sin(a), scale=1.7)
    lake_rocks()
    lake_banks()

    # --- Shore bases: a broken colonnade behind each, a statue's head fallen past it,
    # the building ground in front left clear.
    for cx, side in ((SHORE_HALL[0], 1), (mx(SHORE_HALL)[0], -1)):
        start = 0.62 * math.pi if side == 1 else -0.38 * math.pi
        ruins_ring(cx, SHORE_HALL[1], 32, 7, seed=int(cx), scale=3.4, broken=0.5, start=start, arc=0.76 * math.pi)
        put('head', cx - 40 * side, SHORE_HALL[1] + 14, yaw=1.0 + side, scale=2.8)
        for dz in (-9, 9):
            put('spirit-brazier', cx + 26 * side, SHORE_HALL[1] + dz, scale=1.8)

    # --- Gates: braziers at the top of every ramp, column pairs at the fords.
    for top in four([94, 128]):
        for dx in (-10, 10):
            put('spirit-brazier', top[0] + dx, top[1], scale=1.7)
    for top in four([118, 204]):
        for dz in (-11, 11):
            put('spirit-brazier', top[0], top[1] + dz, scale=1.7)
    for z in FORDS:
        for zz in (z, SIZE - z):
            for dx in (-16, 16):
                for dz in (-9, 9):
                    put(drng.choice(['column-01', 'column-02', 'column-03-v0']), C + dx, zz + dz, scale=3.4)
            # Stepping stones across.
            for k in range(-6, 7):
                x = C + 2.6 * k + drng.uniform(-0.6, 0.6)
                put(drng.choice(['stone-03', 'stone-03-v11', 'stone-03-v16', 'stone-03-v20']), x,
                    zz + drng.uniform(-3, 3), scale=drng.uniform(2.2, 3.0))

    # --- Magic: firefly beds by the forest's edge, glowing mushrooms in its margins,
    # wisps over the lake and the rivers.
    def spots(count, test, spacing, seed):
        rr = random.Random(seed)
        out = []
        for _ in range(count * 400):
            x, z = rr.uniform(36, C - 4), rr.uniform(36, C - 4)
            if test(x, z) and all(math.hypot(x - a, z - b) > spacing for a, b in out) and free(x, z, 3):
                out.append((x, z))
                if len(out) >= count:
                    break
        return out

    for x, z in spots(7, lambda x, z: 1 <= ground.clear(x, z) <= 7 and not ground.wet(x, z)
                      and not near_base(x, z, 26), 40, 41):
        for q in four([x, z]):
            put('glow-flowers', q[0], q[1], scale=drng.uniform(3.8, 4.6))
            for k in range(5):
                a, d = drng.uniform(0, TAU), drng.uniform(2, 6)
                put(drng.choice(['flower-06-01', 'flower-06-02', 'flower-02', 'flower-05']),
                    q[0] + d * math.cos(a), q[1] + d * math.sin(a), scale=drng.uniform(3.5, 5))
    for x, z in spots(12, lambda x, z: 0.5 <= ground.depth(x, z) <= 3.5, 22, 42):
        for q in four([x, z]):
            n = drng.randint(2, 4)
            for k in range(n):
                a, d = drng.uniform(0, TAU), drng.uniform(0, 3.5)
                put(drng.choice(['glow-mushrooms', 'glow-mushrooms', 'glow-mushrooms-tall']),
                    q[0] + d * math.cos(a), q[1] + d * math.sin(a), scale=drng.uniform(9, 14))
    for k in range(6):
        a = k * TAU / 6 + 0.3
        put('lake-wisps', C + 40 * math.cos(a), C + 40 * math.sin(a), elevation=SURFACE, heightMode='absolute')
    for z in (40, 120, SIZE - 40, SIZE - 120):
        put('lake-wisps', C, z, elevation=2.7, heightMode='absolute')

    # --- Rock formations: boulders heaped on the forest's edge, as old as the trees.
    for x, z in spots(10, lambda x, z: 2 <= ground.depth(x, z) <= 9, 34, 43):
        for q in four([x, z]):
            n = drng.randint(3, 6)
            for k in range(n):
                a, d = drng.uniform(0, TAU), drng.uniform(0, 7)
                put(drng.choice(['stone-01', 'stone-02', 'stone-04', 'stone-05', 'stone-06', 'stone-02-v9',
                                 'stone-05-v2', 'stone-01-v13']),
                    q[0] + d * math.cos(a), q[1] + d * math.sin(a), scale=drng.uniform(3.5, 7.5))

    # --- Megapieces by each main (D227): what the grove and the scatter laid under them goes,
    # and the grove's trees stand back from the trunk and the mushrooms.
    pieces, clear = mega_corners()
    for name, x, z, yaw, s, extra in pieces:
        put(name, x, z, yaw=yaw, scale=s, set='mega', **extra)

    def cleared(o):
        for x, z, r, room in clear:
            d = math.hypot(o['x'] - x, o['z'] - z)
            if d < r or (room and d < MEGA_TREE_ROOM and o['asset'].startswith('scenery.ancient.tree-')):
                return True
        return False

    objects = [o for o in c.call('read_document', document=SC)['value']['objects'] if not cleared(o)]
    SCENERY[:] = [o for o in SCENERY if o['asset'].startswith('scenery.mega.') or not cleared(o)]
    print(len(objects), 'scattered and patched,', len(SCENERY), 'placed')
    weather(objects + SCENERY)
    c.call('edit', label='Silver Lake: giants, ruins, gates and magic', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': objects + SCENERY}])



def grass(c):
    """Grass painted cell by cell (terrain/grass-cover.grid, the editor's Grass brush): the
    moss carpet over the open ground, tall grass along the forest's edges and the cliffs'
    feet; none on the roads, the bases' pads, the fords or the water."""
    ground = Ground(PACKAGE)
    span = SIZE + 32

    near_hall = halls()
    # The painted soils (terrain/paint.grid, D188): slice k is the biome's layer k + 1, two
    # samples a cell; grass grows only where the base soil still shows.
    raw = open(os.path.join(PACKAGE, 'terrain', 'paint.grid'), 'rb').read()
    paint = zlib.decompress(raw[16:])
    side = span * 2 + 1
    slices = len(paint) // (side * side)

    def painted(x, z):
        i = int(round(2 * (x + 16)))
        j = int(round(2 * (z + 16)))
        k = j * side + i
        weights = [paint[n * side * side + k] for n in range(slices)]
        return sum(weights) / 255.0, (weights[MOSS - 1] if MOSS <= slices else 0) / 255.0

    cells = bytearray(span * span)
    for gz in range(span):
        for gx in range(span):
            x, z = gx - 16 + 0.5, gz - 16 + 0.5
            if ground.depth(x, z) > 0 or ground.wet(x, z) or ground.wet(x + 1, z + 1):
                continue
            if any(math.hypot(x - hx, z - hz) < 15 for hx, hz in near_hall):
                continue
            if road_near(x, z, 3.2):
                continue
            # A wandering edge to the tall grass, so it reads as growth, not a band.
            wobble = 2.5 * math.sin(x * 0.11 + 1.7) * math.cos(z * 0.09 + 0.4) + 1.5 * math.sin((x + z) * 0.23)
            share, moss = painted(x, z)
            dither = _hash(gx, gz, 9)
            if share > 0.45:
                # Bare soil; a few bluebells where the moss is thick.
                if moss > 0.4 and dither < 0.35:
                    cells[gz * span + gx] = 3
                continue
            if share > 0.25 and dither < (share - 0.25) / 0.2:
                continue
            cells[gz * span + gx] = 2 if ground.clear(x, z) < 7 + wobble else 1
    import base64
    c.call('edit', label='Silver Lake: grass', commands=[
        {'op': 'grid', 'document': f'maps/skirmish/{M}.utcm/terrain/grass-cover.grid', 'element': 'u8',
         'width': span, 'height': span, 'bytes': base64.b64encode(bytes(cells)).decode()}])


if __name__ == '__main__':
    c = mcp.Client()
    if os.path.exists(PACKAGE):
        shutil.rmtree(PACKAGE)
    for attempt in range(60):
        try:
            c.call('create_map', id=M, name=NAME, size=SIZE, biome='enchanted-forest', folder='skirmish')
            break
        except RuntimeError as error:
            if 'check' not in str(error) and 'exists' not in str(error):
                raise
            time.sleep(2)
    c.call('edit', label='Silver Lake: playable area, a cool misty afternoon', commands=[
        {'op': 'set', 'document': D, 'pointer': '/playerStarts', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/bases', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/entities', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/playable',
         'value': {'x': B, 'z': B, 'width': SIZE - 2 * B, 'height': SIZE - 2 * B}},
        {'op': 'set', 'document': D, 'pointer': '/landscape',
         'value': {'environment': {'hour': 15.5, 'playing': False}}},
        {'op': 'set', 'document': PK, 'pointer': '/description',
         'value': 'Four players round a silver lake in an ancient forest. Two rivers, four fords.'},
    ])
    terrain(c)
    if '--terrain' in sys.argv:
        out = os.environ.get('PICTURE', '/tmp/silver-lake.png')
        c.picture(M, out, scale=2)
        c.call('save', force=True)
        print('picture', out)
        sys.exit(0)
    entities(c)
    c.call('save', force=True)
    if '--bare' not in sys.argv:
        dress(c)
        c.call('save', force=True)
        grass(c)
        c.call('save', force=True)
    print(c.call('problems'))
