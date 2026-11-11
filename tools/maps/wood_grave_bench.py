"""Authors Wood Grave Bench, the look-development bench of the `wood-grave` biome (D161),
through the editor's MCP tools. It lays out the reference scene
(`art/styles/target-wood-grave-scene.webp`, a crop of `target-wood-grave-close.webp`) at
play scale, written in the reference's own pixels through the camera of its view (`VIEW`,
`Frame`), so the shot lines up with the picture:

- **the base plateau** (level 2) at the lower left: only its right edge and its cliff are in
  the crop; the rest lies left of it, where the close picture's main base stands (player 1
  starts on it);
- **the stump island** (level 2) across the middle, room for the large stump on its right;
- **the mushroom island** (level 2) at the top, and a grove island at the top right, mostly
  out of the frame;
- **the water** (deep, level 1, its surface 0.75 m under the soil, D141): a pool under the
  log's bank, a narrow channel down the plateau's cliff, and on round the plateau's foot
  out of the frame; its right bank pushes into it as a spit;
- **the crossing** (`LOG`): the bank at the pool's head, open soil where the log will lie;
- calm open soil (level 1) between.

The islands and rims are bare: the cliff kit and the dressing come later.

**Scale.** The concept's main base (the close picture's hive, about 270 of its 2048 pixels)
is a 20-cell main fort, so its frame is about 128 m across, the game's own frame at zoom 1:
the crop is that frame's right 901 pixels, 56 m across (zoom 0.44 on a portrait shot). A
cliff is one level, 3 m. At that scale the concept's cliffs are taller (its island face
reads about 7 m): here the islands' feet follow the picture, so their rims sit lower than
its rims.

**The view** (the reference's framing): pitch 45° from its lily pads (flat discs about 0.68
as tall as wide), the narrowest lens the camera takes (10°), since its pads keep their size
from top to bottom; a portrait shot keeps the game's width, so its height takes a wider
angle than the 16:9 picture it was cut from. The hour is the one a skirmish starts at.

    just shot --map wood-grave-bench --camera 116,88,0.44 --pitch 45 --fov 10 --hour 12 --size 1392x1780 --out target/shots/wood-grave-bench.png

Building it:

    CANOPY_MCP_PORT=<free port> just mcp      # a headless editor (or ./target/release/canopy mcp --data "$PWD")
    CANOPY_MCP_PORT=<port> python3 tools/maps/wood_grave_bench.py

builds the map, or rebuilds it in place when it exists, and paints its ground.

    python3 tools/maps/wood_grave_bench.py ground        # repaints the ground from the saved heights
    python3 tools/maps/wood_grave_bench.py shot [--out <png>] [extra shot arguments]"""
import base64, os, struct, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'terrain'))
from canyon_bench import Frame, fbm  # the capture camera and the smooth noise

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
M = 'wood-grave-bench'
SIZE = 192
BORDER = 8
HALO = 16
PACKAGE = os.path.join(ROOT, 'base', 'maps', 'showcase', f'{M}.utcm')

# The view the reference is framed by: focus x, z (cells), zoom, yaw; pitch (degrees below
# the horizon), lens (vertical degrees at 16:9), the hour, the reference's size; `ground` is
# the height of the open soil at the focus (level 1).
VIEW = {'camera': (116, 88, 0.44, 0), 'pitch': 45, 'fov': 10, 'hour': 12, 'size': '1392x1780',
        'ground': 3.0}
F = Frame(VIEW)

SOIL_H, TOP_H = 3.0, 6.0

# Outlines in the reference's pixels, each point (px, py) on the open soil (3 m) or
# (px, py, height): a top rim seen from above is at 6 m, an island's foot at 3 m. Points far
# outside the picture are where the outline runs on out of the frame.
# The plateau reaches further north out of the frame than the close picture shows, so a
# main base and its workers fit on it.
PLATEAU = [(82, 865, TOP_H), (221, 989, TOP_H), (205, 1200, TOP_H), (190, 1390, TOP_H),
           (5, 1514, TOP_H), (-536, 1622, TOP_H), (-1154, 1468, TOP_H), (-1308, 1081, TOP_H),
           (-1036, 669, TOP_H), (-798, 543, TOP_H), (-454, 483, TOP_H), (-160, 520, TOP_H),
           (-227, 742, TOP_H)]
STUMP_ISLAND = [(250, 470), (330, 360, TOP_H), (480, 290, TOP_H), (700, 295, TOP_H),
                (870, 320, TOP_H), (1000, 290, TOP_H), (1250, 300, TOP_H), (1560, 330, TOP_H),
                (1560, 790), (1392, 765), (1150, 745), (1000, 705), (850, 655), (650, 612),
                (450, 592), (320, 545)]
MUSHROOM_ISLAND = [(290, 215), (420, 262), (560, 278), (720, 245), (880, 165),
                   (860, 40, TOP_H), (700, -30, TOP_H), (500, -40, TOP_H), (340, 40, TOP_H)]
GROVE_ISLAND = [(1130, 120), (1250, 200), (1392, 215), (1600, 200), (1600, -80, TOP_H),
                (1250, -80, TOP_H), (1150, 0, TOP_H)]
ISLANDS = {'stump': STUMP_ISLAND, 'mushroom': MUSHROOM_ISLAND, 'grove': GROVE_ISLAND}
# The water's shore on the open soil: the pool under the log's bank, the spit of the right
# bank, the channel down the plateau's cliff and on round its foot (the plateau, laid after,
# takes back what of this lies under it).
WATER = [(140, 940), (300, 1005), (450, 990), (650, 1010), (850, 1040), (960, 1090), (930, 1160),
         (800, 1185), (620, 1175), (560, 1205), (500, 1265), (470, 1340), (470, 1450), (445, 1560),
         (425, 1700), (415, 1800), (390, 1900), (-700, 1900), (-1350, 1760), (-1480, 1500),
         (-1300, 1300), (-1000, 1300), (-500, 1400), (0, 1300), (100, 1000)]
# Where the log will lie, on the bank at the pool's head: from the open soil (its root end)
# over the bank to the water's edge.
LOG = [(300, 750), (1010, 1000)]
# Player 1's start (world cells, on the building lattice): the plateau's middle, left of the
# crop, near where the close picture's hive stands.
START = (65.5, 93.5)
# Where the plateau's hill down to the open soil may meet its rim (world cells), tried in
# order: its west and north-west sides, left of the frame.
RAMPS = [(42.0, 92.0), (44.0, 84.0), (40.0, 100.0), (52.0, 72.0)]

# The ground layers (base/landscape/biomes/wood-grave.json, D162): 0 the base soil, then
# grass, dirt, waterbed, stones, rock and the extras in order. The base is the open soil's
# pick (trial soil 15, also still at its own place); soils 02–04 are grass, dirt and stones,
# soil NN from 05 is layer NN + 1, and soil 01 is the last extra.
WET = 3  # the waterbed


def soil(nn):
    """The ground layer of trial soil NN."""
    return {1: 32, 2: 1, 3: 2, 4: 4}.get(nn, nn + 1)


# The picks (measured against the reference, docs/decisions.md): the open soil (the base),
# the damp soil beside cliffs and water, and what shows on the islands' and the plateau's
# tops under the clover; the plateau's middle, where the base stands, is open soil.
OPEN, DAMP, TOPS = 0, soil(18), soil(19)
# Damp soil reaches DAMP_REACH cells (wandering) from the water and CLIFF_REACH from a cliff's
# foot: the reference's soil in an island's shadow stays the open soil a few metres out.
DAMP_REACH, CLIFF_REACH = 3.0, 1.6
TOPS_REACH = 6.0


def world(points, h=SOIL_H):
    return [[round(v, 2) for v in F.at(p[0], p[1], p[2] if len(p) > 2 else h)] for p in points]


def grids_of_saved():
    import grids
    terrain = os.path.join(PACKAGE, 'terrain')
    _, side, _, raw = grids.read(os.path.join(terrain, 'heights.grid'))
    heights = struct.unpack(f'<{side * side}f', raw)
    _, _, _, raw = grids.read(os.path.join(terrain, 'water-heights.grid'))
    water = struct.unpack(f'<{side * side}f', raw)
    return heights, water, side - 1


def chamfer(span, seeds, passable):
    """Distance (cells, 8-connected chamfer) from the seed cells, through passable cells."""
    INF = 10 ** 6
    dist = [0.0 if s else INF for s in seeds]
    forward = (range(span), ((-1, 0, 1.0), (0, -1, 1.0), (-1, -1, 1.414), (1, -1, 1.414)))
    backward = (range(span - 1, -1, -1), ((1, 0, 1.0), (0, 1, 1.0), (1, 1, 1.414), (-1, 1, 1.414)))
    for order, steps in (forward, backward):
        for cz in order:
            for cx in order:
                i = cz * span + cx
                if not passable[i]:
                    continue
                for dx, dz, w in steps:
                    x, z = cx + dx, cz + dz
                    if 0 <= x < span and 0 <= z < span:
                        dist[i] = min(dist[i], dist[z * span + x] + w)
    return dist


def paint(heights, water, span):
    """The ground grid: open soil on the low ground, damp soil in a wandering band along every
    cliff's foot and every shore, the tops' mossy soil in a band back from every rim of the
    islands and the plateau (the islands all of it), the waterbed under the water."""
    side = span + 1
    level, wet = [0] * (span * span), [False] * (span * span)
    for cz in range(span):
        for cx in range(span):
            i = cz * span + cx
            corners = [(cz + dz) * side + cx + dx for dz in (0, 1) for dx in (0, 1)]
            level[i] = max(0, round(max(heights[c] for c in corners) / 3.0))
            wet[i] = any(water[c] > heights[c] for c in corners)

    def beside(i, test):
        cz, cx = divmod(i, span)
        return any(0 <= cx + dx < span and 0 <= cz + dz < span and test((cz + dz) * span + cx + dx)
                   for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1)))

    low = [level[i] == 1 and not wet[i] for i in range(span * span)]
    # From every shore and from the foot of every cliff, over the low ground.
    shore = chamfer(span, [low[i] and beside(i, lambda j: wet[j]) for i in range(span * span)], low)
    foot = chamfer(span, [low[i] and beside(i, lambda j: level[j] > 1) for i in range(span * span)], low)
    # From every rim, over the high ground.
    high = [level[i] >= 2 for i in range(span * span)]
    rim = chamfer(span, [high[i] and beside(i, lambda j: level[j] < level[i]) for i in range(span * span)], high)
    plateau = Polygon(world(PLATEAU))
    out = bytearray(span * span)
    for cz in range(span):
        for cx in range(span):
            i = cz * span + cx
            x, z = cx - HALO + 0.5, cz - HALO + 0.5
            if wet[i]:
                out[i] = WET
            elif high[i]:
                # The base plateau keeps open soil where the base stands, the tops' soil in
                # a band along its rim; the islands are all tops.
                band = TOPS_REACH * (0.6 + 0.8 * fbm(x, z, 9, 211))
                out[i] = OPEN if plateau.contains(x, z) and rim[i] > band else TOPS
            else:
                wander = 0.5 + fbm(x, z, 7, 223)
                damp = shore[i] < DAMP_REACH * wander or foot[i] < CLIFF_REACH * wander
                out[i] = DAMP if damp else OPEN
    return out


class Polygon:
    def __init__(self, points):
        self.p = points

    def contains(self, x, z):
        odd = False
        for (ax, az), (bx, bz) in zip(self.p, self.p[1:] + self.p[:1]):
            if (az > z) != (bz > z) and x < ax + (z - az) * (bx - ax) / (bz - az):
                odd = not odd
        return odd


def write_ground():
    import grids
    heights, water, span = grids_of_saved()
    grids.write(os.path.join(PACKAGE, 'terrain', 'ground.grid'), 2, span, span, bytes(paint(heights, water, span)))


def author():
    import mcp
    c = mcp.Client()

    def blocks(op, **kw):
        if 'from_' in kw:
            kw['from'] = kw.pop('from_')
        return c.call('map_blocks', map=M, op=op, **kw)

    D = f'maps/showcase/{M}.utcm/map.json'
    for attempt in range(60):  # a fresh server checks the package first
        try:
            c.call('create_map', id=M, name='Wood Grave Bench', size=SIZE, biome='wood-grave', folder='showcase')
            break
        except RuntimeError as error:
            if 'already exists' in str(error):
                break
            if 'check' not in str(error):
                raise
            time.sleep(2)
    c.call('edit', label='No starts yet; the playable area; the hour held', commands=[
        {'op': 'set', 'document': D, 'pointer': '/playerStarts', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/entities', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/playable',
         'value': {'x': BORDER, 'z': BORDER, 'width': SIZE - 2 * BORDER, 'height': SIZE - 2 * BORDER}},
        {'op': 'set', 'document': D, 'pointer': '/landscape',
         'value': {'environment': {'hour': VIEW['hour'], 'playing': False}}},
    ])
    for ramp in reversed(c.call('map_ramps', map=M, op='list')['ramps']):
        c.call('map_ramps', map=M, op='remove', index=ramp['index'])
    blocks('flat')
    columns = (SIZE + 2 * HALO) // 4 + 1
    c.call('map_shape', map=M, op='set', **{'from': [-HALO, -HALO]}, values=[[0] * columns] * columns)
    # The water first; the plateau and the islands over it.
    blocks('paint', kind='deep', points=world(WATER), fill=True)
    for outline in [PLATEAU] + list(ISLANDS.values()):
        blocks('paint', kind='ground', points=world(outline), fill=True)
        blocks('level', level=2, points=world(outline), fill=True)
    # Their corners cut at 45°, so no rim turns a right angle.
    for outline in [PLATEAU] + list(ISLANDS.values()):
        pts = world(outline)
        xs, zs = [p[0] for p in pts], [p[1] for p in pts]
        blocks('round', from_=[min(xs) - 4, min(zs) - 4], to=[max(xs) + 4, max(zs) + 4])
    # The plateau's way down: a natural hill on its west or north-west side, out of the frame.
    for at in RAMPS:
        try:
            print(c.call('map_ramps', map=M, op='place', at=list(at), width=3, length=3, edges='natural'))
            break
        except RuntimeError as error:
            print('no hill at', at, error)
    S =f'maps/showcase/{M}.utcm/scenery.json'
    c.call('edit', label='Bare: the kit and the dressing come later', commands=[
        {'op': 'set', 'document': S, 'pointer': '/objects', 'value': []},
    ])
    # Player 1's base on the plateau, where the close picture's hive stands; player 2 out of
    # the frame. Written as they are (Place start would also lay amber mines, here in view).
    c.call('edit', label='The starts', commands=[
        {'op': 'set', 'document': D, 'pointer': '/playerStarts', 'value': [
            {'player': 1, 'x': START[0], 'z': START[1], 'setup': 'setup.ants', 'mainFort': 'start.player.1/main-fort'},
            {'player': 2, 'x': 153.5, 'z': 161.5, 'setup': 'setup.ants', 'mainFort': 'start.player.2/main-fort'}]},
    ])
    print(c.call('problems'))
    print(c.call('save', force=True))

    heights, water, span = grids_of_saved()
    c.call('edit', label='Paint the ground', commands=[
        {'op': 'grid', 'document': f'maps/showcase/{M}.utcm/terrain/ground.grid', 'element': 'u8',
         'width': span, 'height': span, 'bytes': base64.b64encode(bytes(paint(heights, water, span))).decode()},
    ])
    info = c.call('map_info', map=M)
    print('map check:', info['problems'], 'unreachable:', info['unreachableFromPlayer1'])
    print(c.call('problems'))
    print(c.call('save', force=True))
    print('log from', world(LOG[:1])[0], 'to', world(LOG[1:])[0])


def shot(argv):
    import argparse
    p = argparse.ArgumentParser()
    p.add_argument('--out', default=os.path.join(ROOT, 'target', 'shots', 'wood-grave-bench.png'))
    p.add_argument('extra', nargs='*')
    a = p.parse_args(argv)
    os.makedirs(os.path.dirname(a.out), exist_ok=True)
    release = os.path.join(ROOT, 'target', 'release')
    subprocess.run([os.path.join(release, 'canopy-cook'), '--data', ROOT, '--out',
                    os.path.join(ROOT, 'target', 'cooked')], cwd=ROOT, check=True)
    cmd = [os.path.join(release, 'canopy'), 'shot', '--data', ROOT, '--map', M,
           '--camera', ','.join(str(x) for x in VIEW['camera']), '--pitch', str(VIEW['pitch']),
           '--fov', str(VIEW['fov']), '--hour', str(VIEW['hour']), '--size', VIEW['size'],
           '--out', a.out] + a.extra
    print(' '.join(cmd))
    subprocess.run(cmd, cwd=ROOT, check=True)


if __name__ == '__main__':
    if sys.argv[1:2] == ['ground']:
        write_ground()
    elif sys.argv[1:2] == ['shot']:
        shot(sys.argv[2:])
    else:
        author()
