"""Authors Canyon Bench, the bench of the Charred biome's cliffs (D125), through the editor's
MCP tools. It holds the two reference compositions (`../UnderTheCanopy-refs/charred/`), each
laid out in the frame of its capture view (VIEWS) so the shot lines up with the picture:

- **A, the canyon's end** (target-a, north-west): a level-2 plateau on the left whose wall
  falls two levels into deep water (level 0); the water runs top to bottom with a bend and
  ends at the top under level-2 ground; on the right a level-1 bank, one level over the
  water, whose ground rises into a sculpted hill towards the top right (D122, no cliff).
- **B, between the two** (target-b, south-east): the camera on a level-2 rim looking north
  across a gap: water at the top of the frame under a big level-4 wall on the far side
  (upper left), a level-2 rim on the right whose wall falls into a channel coming towards
  the camera.

Everything else is a level-2 plateau; both starts stand on it, out of the views.

The ground is painted cell by cell (`terrain/ground.grid`) from the blocks the server made:
sand everywhere, olive grass in a wandering band back from every rim (the level-1 bank
grassy but for its hill), rim rock along the rims in patches, dark wet soil under the water.

    CANOPY_MCP_PORT=<free port> just mcp      # a headless editor (or ./target/release/canopy mcp --data "$PWD")
    CANOPY_MCP_PORT=<port> python3 tools/maps/canyon_bench.py

It creates the map, so remove `base/maps/showcase/canyon-bench.utcm` first to rebuild it.

    python3 tools/maps/canyon_bench.py shots [--out target/shots] [--only a]

captures the bench from the reference views (VIEWS below), and

    python3 tools/maps/canyon_bench.py grass

repaints its ground and grass (`terrain/grass-cover.grid`, D127) from the committed heights."""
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
# the game's default distance; play and the editor stop at 0.309), yaw (degrees, 0 looks north, 90
# west), pitch (degrees below the horizon) and hour.
VIEWS = {
    'a': {'camera': (80, 96, 0.32, 0), 'pitch': 72, 'hour': 16.5, 'size': '1586x1708'},
    'b': {'camera': (184, 204, 0.32, 0), 'pitch': 46, 'hour': 16.5, 'size': '2000x1704'},
}

# View A's frame on the ground: centre and size in cells (the reference's ground at true
# scale, about 40 m across; zoom 0.32 frames it), so the layout is written in the reference
# picture's own coordinates (0–1 across, 0–1 down; north is up).
A_CENTRE, A_SIZE = (80.0, 96.0), (40.0, 43.0)


def fa(u, v):
    return [A_CENTRE[0] + (u - 0.5) * A_SIZE[0], A_CENTRE[1] + (v - 0.5) * A_SIZE[1]]


# A: the water (level 0, deep), from its end at the top under the level-2 ground down past
# the frame's bottom, widening to the right, then on south-east out of the view.
A_WATER = [fa(*p) for p in [
    (0.27, 0.30), (0.35, 0.27), (0.50, 0.28), (0.56, 0.33), (0.58, 0.45), (0.60, 0.56),
    (0.62, 0.64), (0.72, 0.70), (0.86, 0.75), (1.02, 0.80), (1.15, 0.86), (1.22, 1.02),
    (1.15, 1.20), (0.90, 1.24), (0.62, 1.12), (0.56, 0.95), (0.53, 0.80), (0.48, 0.66),
    (0.42, 0.54), (0.32, 0.44)]]
# A: the level-1 bank on the right, from the water to past the frame's right edge; its
# ground rises into the hill towards the top right.
A_BANK = [fa(*p) for p in [
    (0.56, 0.31), (0.62, 0.20), (0.68, -0.05), (0.72, -0.45), (1.40, -0.45), (1.40, 0.82), (1.02, 0.80),
    (0.86, 0.75), (0.72, 0.70), (0.62, 0.64), (0.60, 0.56), (0.58, 0.45)]]
A_HILL = [fa(0.80, 0.08), fa(1.05, 0.20), fa(1.20, 0.40)]

# B, laid out in cells round its focus (B_CENTRE): the far wall (level 4) upper left, the
# pool under it, the channel coming towards the camera between the near rim (left) and
# the right rim.
B_CENTRE = (184.0, 204.0)


def fb(dx, dz):
    # Laid out first for a frame 1.6 times too wide; scaled to true scale here.
    return [B_CENTRE[0] + dx * 0.625, B_CENTRE[1] + dz * 0.625]


B_WALL = [fb(*p) for p in [(-56, -72), (-2, -72), (-2, -40), (-16, -38), (-16, -26), (-56, -24)]]
B_WATER = [fb(*p) for p in [(-16, -38), (12, -40), (13, -12), (12, 30), (5, 30), (5, -8),
                            (-4, -10), (-16, -12)]]

# The big rock masses placed by hand (the rock kit's scenery), as the references' red boxes:
# (scenery, x, z, yaw in degrees, scale), sized to the boxes at true scale.
MASSES = [
    # (scenery, x, z, yaw in degrees, scale, the ground level it stands on): each straddles
    # its rim, about half over the drop, sunk a little into the ground it meets.
    # A: the mass at the canyon's end, overhanging the water's end from the level-2 ground.
    ('scenery.charred-mass-shelf', *fa(0.44, 0.27), 0, 1.3, 2),
    # A: the two big ones on the left rim.
    ('scenery.charred-mass-pair', *fa(0.28, 0.35), 120, 1.1, 2),
    ('scenery.charred-mass-lobes', *fa(0.42, 0.57), 115, 1.4, 2),
    # B: on the far wall's edge: a knob, the shelf over the pool, lobes over the near rim;
    # a slab on the right rim's edge.
    ('scenery.charred-mass-knob', *fb(-20, -30), 0, 1.2, 4),
    ('scenery.charred-mass-shelf', *fb(-8, -40), 0, 1.5, 4),
    ('scenery.charred-mass-lobes', *fb(-40, -26), 20, 1.4, 4),
    ('scenery.charred-mass-slab', *fb(14, -14), 270, 1.0, 2),
]
# How far the masses sink into the ground they stand on (metres), and the tint that brings
# their baked albedo into the references' darker, redder range.
SINK, MASS_TINT = 0.4, '#b89ca4'


def shots(argv):
    import argparse
    p = argparse.ArgumentParser()
    p.add_argument('--out', default=os.path.join(ROOT, 'target', 'shots'))
    p.add_argument('--only')
    p.add_argument('--size')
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
               '--pitch', str(v['pitch']), '--hour', str(v['hour']),
               '--size', a.size or v['size'], '--out', out]
        if 'fov' in v:
            cmd += ['--fov', str(v['fov'])]
        cmd += a.extra
        print(' '.join(cmd))
        subprocess.run(cmd, cwd=ROOT, check=True)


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
            if level[i] == 0 or wet[i]:
                out[i] = WET
                continue
            d = dist[i]
            if level[i] == 1:
                # The low bank: grassy along its edge, sand up its hill.
                if d < 5 + 6 * fbm(x, z, 18, 61) and fbm(x, z, 6, 67) > 0.22:
                    out[i] = GRASS
                continue
            # Grass: a band back from the rim whose depth wanders (6 to 18 cells), broken
            # into stains, plus a few stains out on the open sand.
            reach = 8 + 12 * fbm(x, z, 26, 3)
            stain = fbm(x, z, 7, 11)
            if d < reach and stain > 0.12 + 0.55 * (d / max(reach, 1)):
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
            if wet[i] or level[i] == 0:
                continue
            x, z = cx - HALO + 0.5, cz - HALO + 0.5
            d = dist[i]
            # Grass on the olive stains, and over the rim rock where a stain reaches the rim.
            near_stain = any(ground[min(span - 1, max(0, cz + dz)) * span + min(span - 1, max(0, cx + dx))] == GRASS
                             for dz in range(-3, 4) for dx in range(-3, 4))
            if not (ground[i] == GRASS or (ground[i] == RIM and d < 3 and near_stain)):
                continue
            if d < 2.5 + 3 * fbm(x, z, 6, 61):
                out[i] = RIM_MEADOW
            elif d < 5 + 6 * fbm(x, z, 11, 67):
                out[i] = RIM_GRASS
            else:
                out[i] = SHORT_GRASS
    return out


def under_grass(ground, cover):
    """The ground with the grass layer (its olive soil) under every cell grass grows on,
    so no bright sand shows between the blades."""
    return bytearray(GRASS if c else g for g, c in zip(ground, cover))


def write_grass():
    """Repaints the bench's ground and grass from its committed heights (no editor
    needed)."""
    import grids
    terrain = os.path.join(PACKAGE, 'terrain')
    _, side, _, raw = grids.read(os.path.join(terrain, 'heights.grid'))
    heights = struct.unpack(f'<{side * side}f', raw)
    _, _, _, raw = grids.read(os.path.join(terrain, 'water-heights.grid'))
    water = struct.unpack(f'<{side * side}f', raw)
    span = side - 1
    ground = paint(heights, water, span)
    out = grass(heights, water, ground, span)
    grids.write(os.path.join(terrain, 'grass-cover.grid'), 2, span, span, bytes(out))
    grids.write(os.path.join(terrain, 'ground.grid'), 2, span, span, bytes(under_grass(ground, out)))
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
    blocks('level', from_=[-15.9, -15.9], to=[SIZE + 15.9, SIZE + 15.9], level=2)
    # A: the low bank, then the water through everything.
    blocks('level', points=A_BANK, fill=True, level=1)
    blocks('level', points=A_WATER, fill=True, level=0)
    blocks('paint', points=A_WATER, fill=True, kind='deep')
    # B: the far wall, then the pool and its channel.
    blocks('level', points=B_WALL, fill=True, level=4)
    blocks('level', points=B_WATER, fill=True, level=0)
    blocks('paint', points=B_WATER, fill=True, kind='deep')
    blocks('round', from_=[-15.9, -15.9], to=[SIZE + 15.9, SIZE + 15.9])
    # A's hill: the bank's ground rises about five metres towards the top right.
    c.call('map_shape', map=M, op='raise', points=A_HILL, radius=3, amount=500, falloff=1.0)
    c.call('map_shape', map=M, op='smooth', points=A_HILL, radius=4, strength=0.6)

    S = f'maps/showcase/{M}.utcm/scenery.json'
    c.call('edit', label='The rock masses', commands=[
        {'op': 'set', 'document': S, 'pointer': '/objects', 'value': [
            {'id': f'mass.{k}', 'asset': asset, 'x': round(x, 2), 'z': round(z, 2),
             'elevation': level * 3.0 - SINK, 'heightMode': 'absolute',
             'yaw': round(math.radians(yaw), 4), 'scale': scale, 'tint': MASS_TINT}
            for k, (asset, x, z, yaw, scale, level) in enumerate(MASSES)]},
    ])
    print(c.call('map_place', map=M, kind='start', x=38.5, z=222.5))
    print(c.call('map_place', map=M, kind='start', x=222.5, z=46.5))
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
    cover = grass(heights, water, ground, span)
    ground = under_grass(ground, cover)
    c.call('edit', label='Paint the ground', commands=[
        {'op': 'grid', 'document': f'maps/showcase/{M}.utcm/terrain/ground.grid', 'element': 'u8',
         'width': span, 'height': span, 'bytes': base64.b64encode(bytes(ground)).decode()},
    ])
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
