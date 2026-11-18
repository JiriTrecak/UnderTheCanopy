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
LAKE_SHALLOW, LAKE_DEEP, ISLAND = 64, 52, 13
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
SHALLOWS = blob(C, C, LAKE_SHALLOW, n=40, seed=8, wobble=0.05)
DEEP = blob(C, C, LAKE_DEEP, n=40, seed=9, wobble=0.06)
ISLAND_EDGE = blob(C, C, ISLAND, n=20, seed=10, wobble=0.1)
RIVER = [[C, -14], [C, 40], [C, 72], [C, 86], [C, 98], [C, 128], [C, 142], [C, 154], [C, 184]]
RIVER = [[p[0] + (6 * math.sin(i * 1.1) if 0 < i < len(RIVER) - 1 else 0), p[1]] for i, p in enumerate(RIVER)]
FORDS = [86, 154]   # z of the north river's fords (the south river's mirrored)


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
    call('map_outlines', op='create', points=DEEP, level=1, kind='water', surface=SURFACE, depth=4.0)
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


def put(asset, x, z, yaw=None, scale=1.0, **extra):
    o = {'id': f'dress.{len(SCENERY)}', 'asset': 'scenery.ancient.' + asset, 'x': round(x, 2), 'z': round(z, 2),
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


def ruins_ring(cx, cz, r, count, seed, scale=3.0, broken=0.4):
    """Old columns round a middle, some fallen to stumps."""
    rr = random.Random(seed)
    for k in range(count):
        a = k * TAU / count + rr.uniform(-0.12, 0.12)
        x, z = cx + r * math.cos(a), cz + r * math.sin(a)
        if rr.random() < broken:
            put('column-base-01', x, z, scale=scale * rr.uniform(0.9, 1.1))
        else:
            put(rr.choice(['column-01', 'column-02', 'column-03', 'column-04', 'column-03-v0', 'column-04-v1']),
                x, z, scale=scale * rr.uniform(0.9, 1.15))
        keep(x, z, 2.5)


def dress(c):
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)

    # --- Ground: forest earth along the roads, worn stone at the bases and the fords, soft
    # earth at the cliffs' feet.
    for road in ROADS:
        for q in four_lines(road):
            call('map_paint', layer=1, points=q, radius=4.5, strength=0.75, falloff=0.7, noise=0.25)
    for at in halls():
        call('map_paint', layer=1, points=[at], radius=17, strength=0.35, falloff=0.9, noise=0.6)
        call('map_paint', layer=2, points=[at], radius=11, strength=0.55, falloff=0.8, noise=0.45)
    for z in FORDS:
        for zz in (z, SIZE - z):
            call('map_paint', layer=2, points=[[C - 22, zz], [C - 12, zz]], radius=5, strength=0.5, noise=0.5)
            call('map_paint', layer=2, points=[[C + 12, zz], [C + 22, zz]], radius=5, strength=0.5, noise=0.5)
    for shape in (MAIN_PLATEAU, NATURAL_PLATEAU):
        for q in four_lines(shape):
            call('map_paint', layer=1, points=q + [q[0]], radius=5, strength=0.3, falloff=0.9, noise=0.55)

    # --- The forest: groves through the frame and the pockets.
    ring = [[[-16, -16], [SIZE + 16, -16], [SIZE + 16, SIZE + 16], [-16, SIZE + 16]], playable_edge()]
    call('map_patch', op='create', recipe='patch.ancient-grove', outline=ring, seed=3)
    for i, pocket in enumerate(POCKETS):
        for j, q in enumerate(four_lines(pocket)):
            call('map_patch', op='create', recipe='patch.ancient-grove', outline=[q], seed=10 + 4 * i + j)

    # --- Rims, feet and banks.
    seed = 100
    for shape in (MAIN_PLATEAU, NATURAL_PLATEAU):
        for q in four_lines(shape):
            line = q + [q[0]]
            seed += 1
            call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=line, radius=7, density=0.28,
                 mode='rim', reach=3, seed=seed)
            call('map_scatter', op='scatter', set='scatter.ancient-boulders', points=line, radius=8, density=0.14,
                 mode='foot', reach=3, seed=seed + 50)
            call('map_scatter', op='scatter', set='scatter.ancient-roots', points=line, radius=8, density=0.05,
                 mode='foot', reach=5, seed=seed + 90)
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
         density=0.32, mode='bank', reach=4, seed=seed)
    call('map_scatter', op='scatter', set='scatter.ancient-reeds', points=SHALLOWS + [SHALLOWS[0]], radius=6,
         density=0.5, mode='bank', reach=2, seed=seed + 2)
    call('map_scatter', op='scatter', set='scatter.ancient-rubble', points=SHALLOWS + [SHALLOWS[0]], radius=8,
         density=0.08, mode='bank', reach=3, seed=seed + 1)
    for river in (RIVER, [mz(p) for p in RIVER]):
        seed += 2
        call('map_scatter', op='scatter', set='scatter.ancient-ferns', points=river, radius=18, density=0.28,
             mode='bank', reach=4, seed=seed)
        call('map_scatter', op='scatter', set='scatter.ancient-reeds', points=river, radius=14, density=0.45,
             mode='bank', reach=2, seed=seed + 7)
        call('map_scatter', op='scatter', set='scatter.ancient-rubble', points=river, radius=16, density=0.06,
             mode='bank', reach=3, seed=seed + 1)
    # Meadows of flowers where nobody fights: along the forest's edge behind the bases.
    for at in ([118, 52], [56, 128], [124, 166], [214, 210]):
        for q in four([at[0], at[1]]):
            seed += 1
            call('map_scatter', op='scatter', set='scatter.ancient-flowers', points=[q], radius=10, density=0.16,
                 seed=seed)

    c.call('save', force=True)
    ground = Ground(PACKAGE)
    for o in c.call('read_document', document=SC)['value']['objects']:
        keep(o['x'], o['z'], 1.0)

    # --- The giants: the oldest tree on the island, four more holding up the forest.
    put('tree-03', C, C, yaw=0.6, scale=3.2)
    for (x, z, s, yaw) in ((214, 2, 8.0, 0.4), (266, SIZE - 2, 8.0, 3.5), (2, C - 10, 7.5, 1.9), (SIZE - 2, C + 10, 7.5, 5.0)):
        put('tree-03', x, z, yaw=yaw, scale=s)
    for (x, z) in ((6, 6), (SIZE - 6, 6), (6, SIZE - 6), (SIZE - 6, SIZE - 6)):
        put('tree-02', x, z, scale=6.0)
    # The island's ring of ruins round the tree's roots, braziers at the water's edge.
    ruins_ring(C, C, 10.5, 9, seed=5, scale=3.2, broken=0.45)
    put('head', C + 7, C - 8, yaw=2.4, scale=2.4)
    for a in (0.8, 2.4, 4.0, 5.6):
        put('spirit-brazier', C + 11.5 * math.cos(a), C + 11.5 * math.sin(a), scale=1.7)

    # --- Shore bases: a broken colonnade round each, a statue's head fallen in the grass.
    for cx, side in ((SHORE_HALL[0], 1), (mx(SHORE_HALL)[0], -1)):
        ruins_ring(cx, SHORE_HALL[1], 22, 11, seed=int(cx), scale=3.4, broken=0.5)
        put('head', cx - 14 * side, SHORE_HALL[1] + 17, yaw=1.0 + side, scale=2.8)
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

    objects = c.call('read_document', document=SC)['value']['objects']
    print(len(objects), 'scattered and patched,', len(SCENERY), 'placed')
    c.call('edit', label='Silver Lake: giants, ruins, gates and magic', commands=[
        {'op': 'set', 'document': SC, 'pointer': '/objects', 'value': objects + SCENERY}])



def grass(c):
    """Grass painted cell by cell (terrain/grass-cover.grid, the editor's Grass brush): the
    moss carpet over the open ground, tall grass along the forest's edges and the cliffs'
    feet; none on the roads, the bases' pads, the fords or the water."""
    ground = Ground(PACKAGE)
    span = SIZE + 32
    roads = [q for road in ROADS for q in four_lines(road)]

    def road_near(x, z, r):
        for line in roads:
            for (ax, az), (bx, bz) in zip(line, line[1:]):
                dx, dz = bx - ax, bz - az
                t = max(0.0, min(1.0, ((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz)))
                if math.hypot(x - ax - t * dx, z - az - t * dz) < r:
                    return True
        return False

    near_hall = halls()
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
