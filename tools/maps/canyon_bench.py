"""Authors Canyon Bench, the bench of the Charred biome's cliffs (D125), through the editor's
MCP tools: a red sand plateau at level 3 cut by a canyon two levels deep (to level 1) with a
river at its bottom, one bend, a narrow stretch, and on the east side a level-2 shelf along
the bend, so one- and two-level walls meet where it starts and ends. Ramps lead from the
east plateau down to the shelf and from the shelf to the canyon floor; both starts stand on
the east plateau, out of the way.

The ground is painted cell by cell (`terrain/ground.grid`) from the blocks the server made:
sand everywhere, olive grass stains in a wandering band back from every rim, rim rock along
the rims in patches, dark wet soil on the canyon floor and under the water.

    CANOPY_MCP_PORT=<free port> just mcp      # a headless editor (or ./target/release/canopy mcp --data "$PWD")
    CANOPY_MCP_PORT=<port> python3 tools/maps/canyon_bench.py

It creates the map, so remove `base/maps/showcase/canyon-bench.utcm` first to rebuild it.

    python3 tools/maps/canyon_bench.py shots [--out target/shots] [--only a]

captures the bench from the reference views (VIEWS below) with `just shot`, and

    python3 tools/maps/canyon_bench.py grass

repaints only its grass (`terrain/grass-cover.grid`, D126) from the committed ground."""
import base64, math, os, struct, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'terrain'))

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
M = 'canyon-bench'
SIZE = 256
BORDER = 12
HALO = 16
PACKAGE = os.path.join(ROOT, 'base', 'maps', 'showcase', f'{M}.utcm')

# The capture views matching the references (`canopy shot`): focus x, z (cells), zoom (1 =
# the game's default distance), yaw (degrees, 0 looks north), pitch (degrees below the
# horizon), hour and, where it differs from the game's 34.3, the vertical field of view
# (narrower frames closer than the camera's nearest zoom).
VIEWS = {
    # target-a: the canyon from high above, the river's bend, grass on the west rim.
    'a': {'camera': (116, 124, 0.515, 0), 'pitch': 76, 'hour': 16.5, 'fov': 22},
    # target-b: lower, from the west rim looking east across the water at the shelf, where
    # one- and two-level walls meet (yaw −90 looks east).
    'b': {'camera': (108, 152, 0.52, -90), 'pitch': 50, 'hour': 16.5},
}

# The canyon's middle line (world cells), north to south, with one bend.
LINE = [[150, -24], [150, 80], [142, 100], [120, 122], [104, 144], [104, 280]]
# Its half width in blocks; narrower between NARROW's z.
WIDTH, NARROW, NARROW_WIDTH = 2.4, (186, 222), 1.1
# The shallow ford's z (the rest of the river is deep).
FORD = (148, 232)
# The shelf (level 2) beside the bend, east of the canyon (the canyon cuts its west side).
SHELF = [[138, 82], [174, 82], [174, 132], [142, 186], [98, 186], [98, 140], [128, 110]]


def shots(argv):
    import argparse
    p = argparse.ArgumentParser()
    p.add_argument('--out', default=os.path.join(ROOT, 'target', 'shots'))
    p.add_argument('--only')
    p.add_argument('--size', default='1600x1600')
    p.add_argument('extra', nargs='*')
    a = p.parse_args(argv)
    os.makedirs(a.out, exist_ok=True)
    # `just shot` cooks first (a debug build of the cook); the release binaries do the same.
    release = os.path.join(ROOT, 'target', 'release')
    subprocess.run([os.path.join(release, 'canopy-cook'), '--data', ROOT, '--out',
                    os.path.join(ROOT, 'target', 'cooked')], cwd=ROOT, check=True)
    for name, v in VIEWS.items():
        if a.only and name not in a.only.split(','):
            continue
        out = os.path.join(a.out, f'canyon-{name}.png')
        cmd = [os.path.join(release, 'canopy'), 'shot', '--data', ROOT, '--map', M,
               '--camera', ','.join(str(x) for x in v['camera']),
               '--pitch', str(v['pitch']), '--hour', str(v['hour']), '--size', a.size, '--out', out]
        if 'fov' in v:
            cmd += ['--fov', str(v['fov'])]
        cmd += a.extra
        print(' '.join(cmd))
        subprocess.run(cmd, cwd=ROOT, check=True)


def line_between(points, z0, z1):
    """The part of the polyline between z0 and z1 (it runs north to south)."""
    out = []
    for (ax, az), (bx, bz) in zip(points, points[1:]):
        for t in [i / 16 for i in range(17)]:
            x, z = ax + (bx - ax) * t, az + (bz - az) * t
            if z0 <= z <= z1:
                out.append([x, z])
    return out


def distance_to_line(x, z, points):
    best = 1e9
    for (ax, az), (bx, bz) in zip(points, points[1:]):
        dx, dz = bx - ax, bz - az
        t = max(0.0, min(1.0, ((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz)))
        best = min(best, math.hypot(x - ax - t * dx, z - az - t * dz))
    return best


def hash2(ix, iz, seed):
    h = (ix * 374761393 + iz * 668265263 + seed * 2147483647) & 0xFFFFFFFF
    h = ((h ^ (h >> 13)) * 1274126177) & 0xFFFFFFFF
    return ((h ^ (h >> 16)) & 0xFFFF) / 65535.0


def noise(x, z, scale, seed):
    """Smooth value noise, 0–1, features about `scale` cells across."""
    x, z = x / scale, z / scale
    ix, iz = math.floor(x), math.floor(z)
    fx, fz = x - ix, z - iz
    fx, fz = fx * fx * (3 - 2 * fx), fz * fz * (3 - 2 * fz)
    a, b = hash2(ix, iz, seed), hash2(ix + 1, iz, seed)
    c, d = hash2(ix, iz + 1, seed), hash2(ix + 1, iz + 1, seed)
    return (a * (1 - fx) + b * fx) * (1 - fz) + (c * (1 - fx) + d * fx) * fz


def fbm(x, z, scale, seed):
    return noise(x, z, scale, seed) * 0.62 + noise(x, z, scale * 0.45, seed + 17) * 0.38


# The ground's layers in the biome (base/landscape/biomes/charred.json): 0 sand (the base),
# 1 grass (olive stain), 2 dirt (rim rock), 3 waterbed (dark wet soil).
SAND, GRASS, RIM, WET = 0, 1, 2, 3


def rims(heights, water, span):
    """Each cell's level, whether it is wet, and its distance (cells) from the nearest rim
    of its own level."""
    side = span + 1

    def corner(vx, vz):
        return heights[vz * side + vx]

    level = [0] * (span * span)
    wet = [False] * (span * span)
    for cz in range(span):
        for cx in range(span):
            top = max(corner(cx + dx, cz + dz) for dz in (0, 1) for dx in (0, 1))
            level[cz * span + cx] = max(0, round(top / 3.0))
            wet[cz * span + cx] = any(water[(cz + dz) * side + cx + dx] > heights[(cz + dz) * side + cx + dx]
                                      for dz in (0, 1) for dx in (0, 1))
    # Distance (cells, 8-connected chamfer) from every rim: a cell beside a lower one.
    INF = 10 ** 6
    dist = [INF] * (span * span)

    for cz in range(span):
        for cx in range(span):
            i = cz * span + cx
            for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)):
                x, z = cx + dx, cz + dz
                if 0 <= x < span and 0 <= z < span and level[z * span + x] < level[i]:
                    dist[i] = 0

                    break
    # A chamfer transform in two passes, within each level's own cells.
    forward = (range(span), ((-1, 0, 1.0), (0, -1, 1.0), (-1, -1, 1.414), (1, -1, 1.414)))
    backward = (range(span - 1, -1, -1), ((1, 0, 1.0), (0, 1, 1.0), (1, 1, 1.414), (-1, 1, 1.414)))
    for order, steps in (forward, backward):
        for cz in order:
            for cx in order:
                i = cz * span + cx
                for dx, dz, w in steps:
                    x, z = cx + dx, cz + dz
                    if 0 <= x < span and 0 <= z < span and level[z * span + x] == level[i]:
                        dist[i] = min(dist[i], dist[z * span + x] + w)
    return level, wet, dist


def paint(heights, water, span):
    """The ground grid from the levels the blocks made."""
    level, wet, dist = rims(heights, water, span)
    out = bytearray(span * span)
    for cz in range(span):
        for cx in range(span):
            i = cz * span + cx
            x, z = cx - HALO + 0.5, cz - HALO + 0.5
            if level[i] <= 1 or wet[i]:
                out[i] = WET
                continue
            d = dist[i]
            # Grass: a band back from the rim whose depth wanders (6 to 18 cells), broken
            # into stains, plus a few stains out on the open sand.
            reach = 6 + 12 * fbm(x, z, 26, 3)
            stain = fbm(x, z, 7, 11)
            if d < reach and stain > 0.2 + 0.5 * (d / max(reach, 1)):
                out[i] = GRASS
            elif fbm(x, z, 8, 29) > 0.8:
                out[i] = GRASS
            # Rim rock in patches right along the rim.
            if d <= 1.5 + 2.5 * fbm(x, z, 5, 41) and fbm(x, z, 9, 53) > 0.45:
                out[i] = RIM
    return out


# The biome's grass kinds (`grass` in charred.json, from 1).
RIM_GRASS, SHORT_GRASS, TALL_TUFTS, RIM_MEADOW = 1, 2, 3, 4


def grass(heights, water, ground, span):
    """The grass grid (`terrain/grass-cover.grid`) over the olive stains: dense rim grass
    with tall tufts thickening towards the rim, short grass further back, fading (by the
    renderer) into the sand."""
    level, wet, dist = rims(heights, water, span)
    out = bytearray(span * span)
    for cz in range(span):
        for cx in range(span):
            i = cz * span + cx
            if ground[i] != GRASS or wet[i] or level[i] <= 1:
                continue
            x, z = cx - HALO + 0.5, cz - HALO + 0.5
            d = dist[i]
            if d < 2.5 + 3 * fbm(x, z, 6, 61):
                out[i] = RIM_MEADOW
            elif d < 5 + 6 * fbm(x, z, 11, 67):
                out[i] = RIM_GRASS
            else:
                out[i] = SHORT_GRASS
    return out


def write_grass():
    """Writes the bench's grass from its committed ground (no editor needed)."""
    import grids
    terrain = os.path.join(PACKAGE, 'terrain')
    _, side, _, raw = grids.read(os.path.join(terrain, 'heights.grid'))
    heights = struct.unpack(f'<{side * side}f', raw)
    _, _, _, raw = grids.read(os.path.join(terrain, 'water-heights.grid'))
    water = struct.unpack(f'<{side * side}f', raw)
    _, span, _, ground = grids.read(os.path.join(terrain, 'ground.grid'))
    out = grass(heights, water, ground, span)
    grids.write(os.path.join(terrain, 'grass-cover.grid'), 2, span, span, bytes(out))
    print('grass on', sum(1 for v in out if v), 'cells')


def author():
    import mcp
    import grids
    c = mcp.Client()

    def blocks(op, **kw):
        if 'from_' in kw:
            kw['from'] = kw.pop('from_')
        return c.call('map_blocks', map=M, op=op, **kw)

    for attempt in range(60):  # a fresh server checks the package first
        try:
            c.call('create_map', id=M, name='Canyon Bench', size=SIZE, biome='charred', folder='showcase')
            break
        except RuntimeError as error:
            if 'check' not in str(error):
                raise
            time.sleep(2)
    D = f'maps/showcase/{M}.utcm/map.json'
    c.call('edit', label='No starts yet; the playable area; late afternoon', commands=[
        {'op': 'set', 'document': D, 'pointer': '/playerStarts', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/entities', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/playable',
         'value': {'x': BORDER, 'z': BORDER, 'width': SIZE - 2 * BORDER, 'height': SIZE - 2 * BORDER}},
        {'op': 'set', 'document': D, 'pointer': '/landscape',
         'value': {'environment': {'hour': 16.5, 'playing': False}}},
    ])
    blocks('flat')
    blocks('level', from_=[-15.9, -15.9], to=[SIZE + 15.9, SIZE + 15.9], level=3)
    # The shelf, then the canyon through it.
    blocks('level', points=SHELF, fill=True, level=2)
    blocks('level', points=line_between(LINE, -100, NARROW[0]), radius=WIDTH, level=1)
    blocks('level', points=line_between(LINE, NARROW[1], 400), radius=WIDTH, level=1)
    blocks('level', points=line_between(LINE, NARROW[0] - 8, NARROW[1] + 8), radius=NARROW_WIDTH, level=1)
    # The river fills the canyon's floor wall to wall, so every bank is a wall: deep,
    # but for a shallow ford from the bend through the narrow stretch, where the shelf's
    # ramp comes down. Painted by blocks, so deep and shallow meet in straight lines.
    for z0, z1, radius in ((-100, NARROW[0], WIDTH), (NARROW[1], 400, WIDTH),
                           (NARROW[0] - 8, NARROW[1] + 8, NARROW_WIDTH)):
        blocks('paint', points=line_between(LINE, z0, z1), radius=radius, kind='deep')
    for z0, z1, radius in ((FORD[0], NARROW[0], WIDTH), (NARROW[0] - 8, FORD[1], NARROW_WIDTH)):
        blocks('paint', points=line_between(LINE, z0, z1), radius=radius, kind='shallow')
    # Ramps: the east plateau down to the shelf, the shelf down into the river's ford.
    blocks('ramp', from_=[176, 106], to=[170, 106], radius=1.6, level=3)
    blocks('ramp', from_=[119, 166], to=[113, 166], radius=1.6, level=2)
    blocks('round', from_=[-15.9, -15.9], to=[SIZE + 15.9, SIZE + 15.9])

    print(c.call('map_place', map=M, kind='start', x=206.5, z=42.5))
    print(c.call('map_place', map=M, kind='start', x=206.5, z=214.5))
    print(c.call('problems'))
    print(c.call('save', force=True))

    # The ground, painted from what the blocks made.
    terrain = os.path.join(PACKAGE, 'terrain')
    _, side, _, raw = grids.read(os.path.join(terrain, 'heights.grid'))
    heights = struct.unpack(f'<{side * side}f', raw)
    _, _, _, raw = grids.read(os.path.join(terrain, 'water-heights.grid'))
    water = struct.unpack(f'<{side * side}f', raw)
    span = side - 1
    ground = paint(heights, water, span)
    c.call('edit', label='Paint the ground', commands=[
        {'op': 'grid', 'document': f'maps/showcase/{M}.utcm/terrain/ground.grid', 'element': 'u8',
         'width': span, 'height': span, 'bytes': base64.b64encode(bytes(ground)).decode()},
    ])
    cover = grass(heights, water, ground, span)
    c.call('edit', label='Paint grass', commands=[
        {'op': 'grid', 'document': f'maps/showcase/{M}.utcm/terrain/grass-cover.grid', 'element': 'u8',
         'width': span, 'height': span, 'bytes': base64.b64encode(bytes(cover)).decode()},
    ])
    print(c.call('map_info', map=M))
    print(c.call('problems'))
    print(c.call('save', force=True))


if __name__ == '__main__':
    if sys.argv[1:2] == ['shots']:
        shots(sys.argv[2:])
    elif sys.argv[1:2] == ['grass']:
        write_grass()
    else:
        author()
