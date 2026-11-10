"""Authors Canyon Bench, the bench of the Charred biome's cliffs (D125), through the editor's
MCP tools. It holds the two reference compositions (`../UnderTheCanopy-refs/charred/`), each
laid out through the camera of its capture view (VIEWS, `Frame`), in the reference picture's
own pixels, so the shot lines up with the picture:

- **A, the canyon's end** (target-a, north-west): a level-2 plateau on the left whose wall
  falls two levels into deep water (level 0); the water starts as a pool at the canyon's
  dead end under the big mass, opens into a first basin with a bay, pinches between the
  central mass (which stands on the left bank's diagonal edge) and the bank's nose and
  runs down and to the right, widening; on the right a level-1 bank, one level over the
  water, with boulders standing in the water at its foot, whose ground rises as a hill
  (D128, no cliff) towards the top right. North-east of the view and out of its frame a
  tall mesa (A_MESA) throws the reference's broad shade over the top, the upper right and
  the bank, leaving the left bank and the central mass lit.
- **B, the pool under the arch** (target-b, south-east): the camera on open level-2 ground
  (sand in front, grass towards its lip) looking north over a round pool two levels down;
  on the right a grass promontory a level up, its nose pointing at the pool and its west
  cliff running towards the camera; upper left a tall rock mass (level 6) whose face steps
  back over the pool; north-east a wall (level 15), dark behind the pool, whose shade lies
  over the whole view.

Everything else is a level-2 plateau; both starts stand on it, out of the views.

The ground and the grass are painted cell by cell (`terrain/ground.grid`,
`terrain/grass-cover.grid`) from the blocks the server made: by the references' regions
inside a view, and elsewhere sand with olive grass in a wandering band back from every rim,
rim rock along the rims in patches, dark wet soil under the water.

    CANOPY_MCP_PORT=<free port> just mcp      # a headless editor (or ./target/release/canopy mcp --data "$PWD")
    CANOPY_MCP_PORT=<port> python3 tools/maps/canyon_bench.py

It builds the map, or rebuilds it in place when it exists (keeping the map's own light).

    python3 tools/maps/canyon_bench.py shots [--out target/shots] [--only a]

captures the bench from the reference views (VIEWS below), and

    python3 tools/maps/canyon_bench.py grass

repaints its ground and grass (D127) from the committed heights."""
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
# the game's default distance; play and the editor stop at 0.309), yaw (degrees, 0 looks
# north, 90 west), pitch (degrees below the horizon), the lens (vertical degrees at 16:9;
# the game's when absent) and hour. `ground` is the height of the ground at the focus, which
# the camera stands on: the layout below is projected through it, so the focus must lie on
# flat ground of that height, a whole cell clear of any rim (the drawn ground's rim vertex
# is already down the wall), or over deep water, where the camera stands at height 0. A's
# focus is over the canyon's water: the same eye and direction as its first camera
# (79.0, 98.6, zoom 0.32 on the plateau at 6 m), whose focus the water has since taken.
VIEWS = {
    'a': {'camera': (79.422, 95.162, 0.34705, -7), 'pitch': 60, 'fov': 16, 'hour': 16.5,
          'size': '1586x1708', 'ground': 0.0},
    'b': {'camera': (184, 204, 0.32, 0), 'pitch': 46, 'fov': 16, 'hour': 16.5,
          'size': '2000x1704', 'ground': 6.0},
}

# The game's lens (crates/render/src/camera.rs): 128 cells across at zoom 1 and 16:9.
GAME_ASPECT, GAME_WIDTH = 16 / 9, 128.0
GAME_FOV = 70 / math.hypot(1, GAME_ASPECT)


class Frame:
    """A capture view's camera as the renderer builds it, so a layout can be written in its
    reference picture's pixels: `at(px, py, h)` is the world point (x, z) the pixel shows on
    ground of height `h`, `pixel(x, h, z)` the other way."""

    def __init__(self, view):
        fx, fz, zoom, yaw = view['camera']
        self.w, self.h = (int(v) for v in view['size'].split('x'))
        half = math.tan(math.radians(view.get('fov', GAME_FOV)) / 2)
        distance = zoom * GAME_WIDTH / (2 * half * GAME_ASPECT)
        aspect = self.w / self.h
        limit = math.tan(math.radians(min(75.0, 2 * view['pitch'] - 10)) / 2)
        self.tan_v = min(half * max(1.0, GAME_ASPECT / aspect), limit)
        self.tan_h = self.tan_v * aspect
        p, y = math.radians(view['pitch']), math.radians(yaw)
        off = (math.sin(y) * math.cos(p), math.sin(p), math.cos(y) * math.cos(p))
        self.eye = (fx + off[0] * distance, view['ground'] + off[1] * distance, fz + off[2] * distance)
        f = self.f = tuple(-v for v in off)
        n = math.hypot(f[2], f[0])
        r = self.r = (-f[2] / n, 0.0, f[0] / n)
        self.u = (r[1] * f[2] - r[2] * f[1], r[2] * f[0] - r[0] * f[2], r[0] * f[1] - r[1] * f[0])

    def at(self, px, py, h):
        nx, ny = (2 * px / self.w - 1) * self.tan_h, (1 - 2 * py / self.h) * self.tan_v
        d = [self.f[i] + self.r[i] * nx + self.u[i] * ny for i in range(3)]
        t = (h - self.eye[1]) / d[1]
        return [self.eye[0] + d[0] * t, self.eye[2] + d[2] * t]

    def pixel(self, x, h, z):
        v = (x - self.eye[0], h - self.eye[1], z - self.eye[2])
        depth = sum(a * b for a, b in zip(v, self.f))
        nx = sum(a * b for a, b in zip(v, self.r)) / depth / self.tan_h
        ny = sum(a * b for a, b in zip(v, self.u)) / depth / self.tan_v
        return (nx + 1) / 2 * self.w, (1 - ny) / 2 * self.h

    def line(self, h, points):
        """Pixels (px, py), or (px, py, own height), as world points on ground of height `h`."""
        return [self.at(p[0], p[1], p[2] if len(p) > 2 else h) for p in points]


A = Frame(VIEWS['a'])

# View A's blocks, one character a column (4 x 4 cells), from column A_ORIGIN (x, z in
# blocks) east and south: `.` the plateau (level 2), `1` the right bank's shelf (level 1),
# `w` deep water (level 0), `h` the hill (D128 slope) that brings the upper right's high
# ground down onto the shelf with no wall. Read off the reference through the view's camera
# (`Frame`): the channel's narrow head upper left, the first basin, the pinch between the
# left bank's diagonal edge and the shelf's nose (right), then widening to the bottom right.
A_ORIGIN = (14, 15)
A_BLOCKS = [
    '......hh..........',  # 15  z 60
    '......hh..........',  # 16
    '......hh..........',  # 17
    '......hh..........',  # 18  z 72: the head's taper (a cut corner of water)
    '...w...hh.........',  # 19  the head: the pool at the canyon's dead end
    '...ww..hh.........',  # 20  z 80: the head opens east into the basin
    '....ww11hhh.......',  # 21  the first basin, the shelf's nose east of it
    '....www11hhhh.....',  # 22  z 88: the basin's bay under the building's rock
    '.....ww1111hhhh...',  # 23  the pinch; the left bank's diagonal starts (23 to 26)
    '.....www11111hhhh.',  # 24  z 96: the central mass stands on this edge
    '.....wwww111111hh.',  # 25
    '......www11111111.',  # 26  z 104: the diagonal's lower end
    '......www11111111.',  # 27
    '......wwww1111111.',  # 28  z 112
    '......wwww1111111.',  # 29
    '......wwww1111111.',  # 30  z 120
    '......wwww1111111.',  # 31
    '......wwww1111111.',  # 32
    '......wwww1111111.',  # 33  z 132, out of the frame
]
# Corners cut at 45 degrees (block x, z, the corner cut away, which takes the lower ground
# beside it), so no shore turns a right angle: the head's taper, its mouth into the basin,
# the shelf's nose and its diagonal shore, and the left bank's diagonal from the basin's
# bay down to the straight lower wall (one block in two: a cut, a block's run, a cut).
A_CUTS = [
    (17, 18, 'sw'), (19, 20, 'sw'), (17, 21, 'ne'), (20, 21, 'sw'),
    (18, 23, 'ne'), (19, 26, 'ne'), (21, 23, 'sw'), (22, 24, 'sw'), (23, 27, 'sw'),
]
# View A's caster: a mesa north-east of the view and out of its frame, whose shadow (at the
# view's hour a caster of height h shades 1.47 h towards x -0.74, z +0.68) lies over the
# upper right, the top and the right bank, and ends along the canyon. Each row: block z and
# its first block x; it runs east to A_MESA_EAST. Its rim is what the shadow's edge copies
# (the light pass's reading of the reference's shade): the north rim runs west-south-west
# (a stair of cuts, one block south for two west) to a nose near (124, 40), whose shadow
# lands on the head's rocks; from the nose the west rim runs south along x 128 to z 56, then
# steps out to x 136 with the bank. It stands at the highest level there is.
A_MESA_LEVEL, A_MESA_EAST = 15, 42
A_MESA = [(5, 39), (6, 37), (7, 35), (8, 33), (9, 31), (10, 31), (11, 32), (12, 32), (13, 32),
          (14, 32), (15, 33)] + [(z, 34) for z in range(16, 25)]
A_MESA_CUTS = [(39, 5, 'nw'), (37, 6, 'nw'), (35, 7, 'nw'), (33, 8, 'nw'), (31, 9, 'nw'),
               (31, 10, 'sw'), (32, 14, 'sw'), (33, 15, 'sw')]


B = Frame(VIEWS['b'])

# View B's blocks from column B_ORIGIN: `.` the open ground (level 2), sand in front and
# grass towards its lip; `w` the round pool two levels under it; `p` the grass promontory
# a level up (level 3), its rounded nose pointing west at the pool and its west cliff
# running south towards the camera; `T` the tall rock mass (level 6) whose face runs
# diagonally from the left edge to behind the pool; `E` the wall north-east of the pool
# (level 15), dark behind it, which throws the reference's shade over the whole view. The
# strip west of `T` stays open ground.
B_ORIGIN = (38, 40)
B_BLOCKS = [
    '...TTTTTTTTTTTTTTTTTT',  # 40  z 160
    '...TTTTTTTTTTTTTTTTTT',  # 41
    '...TTTTTTTTTTTTTTTTTT',  # 42
    '...TTTTTTwwEEEEEEEEEE',  # 43  z 172: the pool's far end under the two walls
    '...TTTTTwwwwEEEEEEEEE',  # 44
    '...TTTTwwwwwEEEEEEEEE',  # 45  z 180
    '...TTTwwwwwwEEEEEEEEE',  # 46
    '...TTTwwwwwwEEEEEEEEE',  # 47  z 188
    '...TTwwwwwppppppppppp',  # 48  the promontory's north rim and nose
    '....T..wwpppppppppppp',  # 49  z 196: the lip's point into the pool
    '.........pppppppppppp',  # 50  z 200: the lip; the promontory's west cliff from here
    '.........pppppppppppp',  # 51
    '.........pppppppppppp',  # 52
    '.........pppppppppppp',  # 53  z 212: the rim steps back under the slab plate
    '..........ppppppppppp',  # 54
    '..........ppppppppppp',  # 55
    '..........ppppppppppp',  # 56
    '..........ppppppppppp',  # 57
    '..........ppppppppppp',  # 58  z 232, out of the frame
]
# B's corners: the pool's round far end and the tall mass's face stepping back over it, the
# promontory's nose, the lip's point, the mass's foot turning onto the open ground, and
# the promontory's rim stepping back towards the camera.
B_CUTS = [
    (46, 43, 'se'), (49, 43, 'sw'), (45, 44, 'se'), (44, 45, 'se'), (43, 47, 'se'),
    (48, 48, 'nw'), (42, 49, 'sw'), (43, 49, 'nw'), (44, 49, 'ne'), (47, 49, 'nw'),
    (47, 53, 'sw'),
]

# The tall mass's top is broken rock, not a table: one Roughen stroke (D122) over its inner
# corners, B_ROUGH centimetres at most, a narrow brush that leaves its rim's corners (which
# its foot shares) alone.
B_ROUGH, B_ROUGH_REACH = 160, 0.5
B_ROUGH_STROKE = [[168, 164], [232, 164], [232, 168], [168, 168], [168, 172], [184, 172],
                  [180, 176], [168, 176], [168, 180], [176, 180], [172, 184], [168, 184],
                  [168, 188], [172, 188], [168, 192]]
# Columns this high are rock masses standing in for the big models: closed rock, their tops
# painted rock.
MASS_LEVEL = 5

# Each view's block map: its origin (block x, z), rows, cuts and each character's level.
SPOTS = {
    'a': (A_ORIGIN, A_BLOCKS, A_CUTS, {'.': 2, '1': 1, 'h': 1, 'w': 0}),
    'b': (B_ORIGIN, B_BLOCKS, B_CUTS, {'.': 2, 'w': 0, 'p': 3, 'T': 6, 'E': 15}),
}


def block_map(view):
    return SPOTS[view]


def runs(view, kind):
    """Runs of one kind of column in a view's rows: (first block x, last block x, block z)."""
    origin, rows = SPOTS[view][:2]
    out = []
    for dz, row in enumerate(rows):
        dx = 0
        while dx < len(row):
            if row[dx] != kind:
                dx += 1
                continue
            end = dx
            while end + 1 < len(row) and row[end + 1] == kind:
                end += 1
            out.append((origin[0] + dx, origin[0] + end, origin[1] + dz))
            dx = end + 1
    return out


def outline(view, kind):
    """The outline (cells) round the columns of one kind, each row one run, rows touching."""
    found = runs(view, kind)
    west = [p for a, _, z in found for p in ([a * 4, z * 4], [a * 4, z * 4 + 4])]
    east = [p for _, b, z in found for p in ([b * 4 + 4, z * 4], [b * 4 + 4, z * 4 + 4])]
    return west + east[::-1]


def am(scenery, px, py, yaw, scale, level, back=None, ridge=None, sink=None):
    """A mass of view A by where its foot's centre shows in the reference (pixels)."""
    return (scenery, *A.at(px, py, level * 3.0), yaw, scale, level, back, ridge, sink)


# A mass is sunk into the ground it stands on (metres), never set on it; one in water wades
# less deep (WADE), its foot on the bed. Behind and beside it the ground rises against it with
# the Shape tool (D122): one raise stroke along an arc round its back, MOUND centimetres
# high at the arc and gone MOUND_REACH blocks from it. MASS_TINT brings the masses' baked
# albedo down to the references' (the light pass's measure).
SINK, WADE, MASS_TINT = 1.0, 0.4, '#7f6c71'
MOUND, MOUND_REACH, MOUND_FALLOFF = 150, 1.5, 0.85
# The big rock masses placed by hand (the rock kit's scenery): (scenery, x, z, yaw in
# degrees, scale, the ground level it stands on, back, ridge, sink). `back` is the bearing
# (degrees, 0 north, 90 east) of the ground behind a mass, which rises against it as a
# mound; masses naming the same `ridge` share one mound running behind them all. `sink`
# is how deep it stands in its ground (metres) where that is not SINK.
MASSES = [
    # A: three on the plateau round the canyon's head, the big one over the water's end.
    am('scenery.charred-mass-lobes', 220, 220, 0, 0.85, 2, 350),
    am('scenery.charred-mass-pair', 480, 215, 0, 1.0, 2),
    am('scenery.charred-mass-shelf', 690, 300, -23, 1.45, 2, 40),
    # A: the central mass on the left bank's diagonal edge, its water side over the wall,
    # and the chunk under it.
    ('scenery.charred-mass-pair', 72.2, 99.4, 0, 1.5, 2, 280, 'bank', None),
    ('scenery.charred-mass-lobes', 75.1, 105.7, 30, 0.95, 2, 250, 'bank', None),
    # A: the boulders at the foot of the shelf's shore, standing in the water: they narrow
    # the pinch and carry the waterline in from the shelf's rim.
    am('scenery.charred-mass-lobes', 950, 835, 20, 0.75, 0, sink=WADE),
    am('scenery.charred-mass-pair', 1150, 915, 0, 0.95, 0, sink=WADE),
    am('scenery.charred-mass-lobes', 1250, 1115, 40, 0.9, 0, sink=WADE),
    am('scenery.charred-mass-pair', 1480, 1400, 30, 1.1, 0, sink=WADE),
    am('scenery.charred-mass-slab', 1500, 1620, 70, 0.9, 0, sink=WADE),
    # B: the flat slab plate lying in the promontory's rim where the rim steps back (at
    # 190.4, 211.0, its top just over the grass and its end out over the cliff) waits for
    # its model: no mass there is flat enough to stand in for it.
]
# No mound within this reach (metres) of the canyon head's taper: its corners stand at the
# water and cannot rise, so a mound beside them would leave a pit behind the head.
MOUND_CLEAR = (70.0, 74.0, 5.0)
# Each mass model's footprint radius (metres at scale 1).
MASS_RADIUS = {'knob': 2.0, 'lobes': 3.2, 'pair': 3.4, 'shelf': 3.3, 'slab': 3.0}


# The small plants and dead wood (scenery.charred-<piece>), standing on the ground: (piece,
# x, z, yaw in radians, scale). Where a reference shows a plant, the nearest piece stands
# there; the rest keep to how the references dress such ground: rosettes at rock feet and
# along rims in twos and threes, flat rosettes in thin grass, spear leaves in pairs against
# rock, bushes at grass edges, dead wood alone on open sand, groups well apart, open sand
# almost bare.
PLANTS = [
    # A, left bank: against the head's rocks, on the open sand west of them, beside the
    # central mass, in the thin grass under it and down the rim.
    ('spearleaf', 62.5, 78.4, 1.58, 1.1),
    ('spearleaf', 63.4, 77.6, 1.391, 0.8),
    ('sage-bush', 75.4, 73.2, -3.006, 1.0),
    ('dead-bush', 61.7, 88.1, 3.016, 1.0),
    ('twigs', 62.7, 89.4, 0.681, 0.9),
    ('spearleaf', 69.2, 92.5, 2.95, 1.0),
    ('spearleaf', 68.8, 94.0, 2.38, 0.8),
    ('rosette', 64.1, 97.9, 0.069, 1.05),
    ('rosette', 66.7, 97.8, 0.511, 0.9),
    ('agave', 62.6, 102.3, 0.57, 1.0),
    ('agave', 63.1, 103.7, 0.36, 0.85),
    ('rosette', 75.1, 111.4, -0.102, 0.95),
    ('rosette', 75.2, 114.0, -2.664, 1.1),
    ('rosette', 74.2, 116.5, -0.672, 0.9),
    ('agave', 77.2, 118.3, 0.494, 0.8),
    ('branch', 64.0, 113.6, -1.36, 1.0),
    # A, right bank: at the head's grass, and dark in the shaded sward.
    ('sage-bush', 84.7, 88.9, -2.72, 0.9),
    ('dry-shrub', 90.6, 92.3, 0.58, 1.0),
    ('dead-bush', 94.0, 105.5, -2.04, 0.9),
    # B: along the pool's lip and at the wall's foot, in the sward, on the promontory's rim
    # and back, and alone on the open sand.
    ('rosette', 169.3, 200.8, 1.72, 1.0),
    ('rosette', 171.1, 201.6, 0.46, 0.85),
    ('agave', 173.2, 200.7, 0.92, 0.9),
    ('rosette', 175.2, 198.9, 1.4, 1.0),
    ('rosette', 178.0, 199.7, -2.67, 1.05),
    ('rosette', 179.7, 200.0, 1.62, 0.9),
    ('dead-bush', 183.9, 200.4, -1.46, 0.9),
    ('dry-shrub', 182.2, 203.7, -2.16, 0.9),
    ('rosette', 191.6, 198.4, 0.79, 0.95),
    ('rosette', 191.0, 200.6, 1.15, 0.85),
    ('spearleaf', 200.5, 193.6, -1.87, 1.0),
    ('spearleaf', 203.2, 193.9, 3.11, 0.85),
    ('twigs', 166.3, 215.5, 2.61, 0.9),
]


def mounds():
    """The raise strokes (world points) of the mounds: one for each ridge, along the arcs
    behind its masses, in their order."""
    ridges = {}
    for k, (scenery, x, z, _, scale, _, back, ridge, _) in enumerate(MASSES):
        if back is None:
            continue
        r = 0.85 * scale * MASS_RADIUS[scenery.rsplit('-', 1)[1]]
        arc = [[round(x + r * math.sin(math.radians(back + turn)), 2),
                round(z - r * math.cos(math.radians(back + turn)), 2)] for turn in (-60, 0, 60)]
        cx, cz, reach = MOUND_CLEAR
        ridges.setdefault(ridge or k, []).extend(
            p for p in arc if math.hypot(p[0] - cx, p[1] - cz) > reach)
    return list(ridges.values())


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
# 1 grass (olive stain), 2 dirt (rim rock in patches), 3 waterbed (dark wet soil), 5 rock
# (solid rim rock).
SAND, GRASS, RIM, WET, ROCK = 0, 1, 2, 3, 5
# The biome's grass kinds (`grass` in charred.json, from 1).
NONE, RIM_GRASS, SHORT_GRASS, TALL_TUFTS, RIM_MEADOW = 0, 1, 2, 3, 4


def rims(heights, water, span):
    """Each cell's height (its highest corner), whether it is wet, and its distance (cells)
    from the nearest rim of its own level."""
    side = span + 1

    def corner(vx, vz):
        return heights[vz * side + vx]

    level = [0] * (span * span)
    top = [0.0] * (span * span)
    wet = [False] * (span * span)
    for cz in range(span):
        for cx in range(span):
            top[cz * span + cx] = max(corner(cx + dx, cz + dz) for dz in (0, 1) for dx in (0, 1))
            level[cz * span + cx] = max(0, round(top[cz * span + cx] / 3.0))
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
    return level, top, wet, dist


def paint(level, wet, dist, span):
    """The ground grid from the levels the blocks made, where no view says otherwise."""
    out = bytearray(span * span)
    for cz in range(span):
        for cx in range(span):
            i = cz * span + cx
            x, z = cx - HALO + 0.5, cz - HALO + 0.5
            if level[i] == 0 or wet[i]:
                out[i] = WET
                continue
            d = dist[i]
            if level[i] >= MASS_LEVEL:
                out[i] = ROCK
                continue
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


def grass(level, wet, dist, ground, span):
    """The grass grid (`terrain/grass-cover.grid`) over the olive stains: dense rim grass
    with tall tufts thickening towards the rim, short grass further back, fading (by the
    renderer) into the sand."""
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


def within(outline, px, py):
    odd = False
    for (ax, ay), (bx, by) in zip(outline, outline[1:] + outline[:1]):
        if (ay > py) != (by > py) and px < ax + (py - ay) * (bx - ax) / (by - ay):
            odd = not odd
    return odd


# View A's ground in its reference's pixels. The sward: along the top left (short blades over
# the stain), and the whole lower left below the building as one dense carpet, thinning to
# short grass and bare sand only in a band along the frame's left edge (A_EDGE). The dark
# meadow with tall tufts between the building and the central mass and in the mass's shade
# down to the palms. Reeds under the building by the water. A darker fringe behind the big
# mass. The rims are clean sand: painted rock there only read as stains.
A_SWARD = [[(-300, -300), (700, -300), (700, 90), (600, 140), (330, 120), (90, 120), (-300, 150)],
           [(-300, 700), (80, 700), (110, 860), (620, 860), (700, 1200), (730, 1420),
            (760, 1600), (740, 2000), (-300, 2000)]]
A_TALL = [[(150, 860), (620, 860), (640, 1000), (400, 1060), (150, 1000)],
          [(300, 1110), (540, 1130), (700, 1200), (730, 1420), (760, 1600), (740, 2000),
           (600, 2000), (560, 1708), (500, 1450), (350, 1380)]]
A_EDGE = 170
A_REEDS = [(360, 590), (520, 600), (545, 700), (520, 765), (370, 765)]
A_FRINGE = [(600, 90), (700, 60), (820, 150), (800, 210), (640, 170)]
# Ground lower than this (metres) is the right bank: its shelf and the hill coming down on it.
A_LOW = 5.6


def a_ground(px, py, x, z, d, low):
    """The ground layer and grass kind of a dry cell of view A showing at pixel (px, py);
    `d` is its distance from its level's rim (cells), `low` its lowest corner's height.
    The regions' edges wander."""
    if low < A_LOW:
        # The shelf's dark grass, thick along the water; it climbs the hill's foot and
        # thins out into the sand that comes down the hill.
        rise = (low - 3.0) / 3.0
        if rise > 0.1 + 0.35 * fbm(x, z, 7, 103):
            return SAND, NONE
        if rise <= 0 and d < 2.5:
            return GRASS, RIM_MEADOW
        return GRASS, TALL_TUFTS if fbm(x, z, 4, 101) > 0.74 else RIM_GRASS
    px += (fbm(x, z, 6, 83) - 0.5) * 110
    py += (fbm(x, z, 6, 89) - 0.5) * 110
    if within(A_REEDS, px, py):
        return GRASS, TALL_TUFTS
    if any(within(o, px, py) for o in A_TALL):
        return GRASS, TALL_TUFTS if fbm(x, z, 4, 97) > 0.66 else RIM_MEADOW
    if within(A_SWARD[0], px, py) or within(A_FRINGE, px, py):
        return GRASS, RIM_GRASS if within(A_FRINGE, px, py) else SHORT_GRASS
    if within(A_SWARD[1], px, py):
        edge = px < A_EDGE + (fbm(x, z, 9, 79) - 0.5) * 160
        if fbm(x, z, 5, 71) > (0.64 if edge else 0.86):
            return SAND, NONE
        return GRASS, SHORT_GRASS if edge else RIM_GRASS
    return SAND, NONE


# View B's ground in its reference's pixels: the grass on the open ground, from the lip back
# to where the sand begins (the sand's edge wanders); the promontory's top is all grass up
# to its bare rim.
B_SWARD = [(-300, 560), (1300, 560), (1300, 1340), (1160, 1420), (1100, 1300), (1000, 1150),
           (800, 1100), (600, 980), (300, 940), (0, 900), (-300, 880)]


# Below this row of the reference the promontory's grass has thinned to dry ground (at the
# rim; it thins sooner further right), and left of this column its rim is a bare rock lip.
B_DRY, B_LIP = 1080, 1335


def b_ground(px, py, x, z, d, level):
    """The ground layer and grass kind of a dry cell of view B, as `a_ground`."""
    if level > 3:
        return ROCK, NONE
    if level == 3:
        if d < 1.2 or px < B_LIP + (fbm(x, z, 4, 161) - 0.5) * 60:
            return RIM, NONE
        # The promontory: grass behind its nose, thinning to dry ground towards the camera.
        if py > B_DRY - (px - B_LIP) * 0.2 + (fbm(x, z, 9, 163) - 0.5) * 300:
            return (GRASS, SHORT_GRASS) if fbm(x, z, 4, 167) > 0.74 else (SAND, NONE)
        if d < 3.5 + 2 * fbm(x, z, 5, 113):
            return GRASS, TALL_TUFTS if fbm(x, z, 3, 127) > 0.5 else RIM_MEADOW
        return GRASS, RIM_GRASS if fbm(x, z, 6, 131) > 0.35 else SHORT_GRASS
    px += (fbm(x, z, 6, 137) - 0.5) * 120
    py += (fbm(x, z, 6, 139) - 0.5) * 120
    if not within(B_SWARD, px, py):
        return SAND, NONE
    if d < 2.5 + 2 * fbm(x, z, 5, 149):
        return GRASS, TALL_TUFTS if fbm(x, z, 3, 151) > 0.45 else RIM_MEADOW
    return GRASS, RIM_GRASS if fbm(x, z, 5, 157) > 0.55 else SHORT_GRASS


def cover(heights, water, span):
    """The ground and grass grids: the views' regions inside their frames, the rims' bands
    elsewhere, and the grass layer (its olive soil) under every cell grass grows on, so no
    bright sand shows between the blades."""
    level, top, wet, dist = rims(heights, water, span)
    ground = paint(level, wet, dist, span)
    blades = grass(level, wet, dist, ground, span)
    margin = 160
    for cz in range(span):
        for cx in range(span):
            i = cz * span + cx
            if wet[i] or level[i] == 0:
                continue
            x, z = cx - HALO + 0.5, cz - HALO + 0.5
            for name, frame in (('a', A), ('b', B)):
                focus = VIEWS[name]['camera']
                if abs(x - focus[0]) > 60 or abs(z - focus[1]) > 60:
                    continue
                px, py = frame.pixel(x, top[i], z)
                if not (-margin < px < frame.w + margin and -margin < py < frame.h + margin):
                    continue
                if name == 'a':
                    low = min(heights[(cz + dz) * (span + 1) + cx + dx] for dz in (0, 1) for dx in (0, 1))
                    soil, kind = a_ground(px, py, x, z, dist[i], low)
                else:
                    soil, kind = b_ground(px, py, x, z, dist[i], level[i])
                # The rim rock stays where it lies along a rim's bare edge; view A's rims
                # are clean sand (their rock is the walls' and the masses').
                ground[i] = RIM if name != 'a' and soil == SAND and ground[i] == RIM else soil
                if level[i] >= MASS_LEVEL:
                    ground[i] = ROCK
                blades[i] = kind
    ground = bytearray(GRASS if c else g for g, c in zip(ground, blades))
    return ground, blades


def saved_grids():
    import grids
    terrain = os.path.join(PACKAGE, 'terrain')
    _, side, _, raw = grids.read(os.path.join(terrain, 'heights.grid'))
    heights = struct.unpack(f'<{side * side}f', raw)
    _, _, _, raw = grids.read(os.path.join(terrain, 'water-heights.grid'))
    water = struct.unpack(f'<{side * side}f', raw)
    return heights, water, side - 1


def write_grass():
    """Repaints the bench's ground and grass from its committed heights (no editor
    needed)."""
    import grids
    heights, water, span = saved_grids()
    ground, blades = cover(heights, water, span)
    terrain = os.path.join(PACKAGE, 'terrain')
    grids.write(os.path.join(terrain, 'grass-cover.grid'), 2, span, span, bytes(blades))
    grids.write(os.path.join(terrain, 'ground.grid'), 2, span, span, bytes(ground))
    print('grass on', sum(1 for v in blades if v), 'cells')


def author():
    import mcp
    c = mcp.Client()

    def blocks(op, **kw):
        if 'from_' in kw:
            kw['from'] = kw.pop('from_')
        return c.call('map_blocks', map=M, op=op, **kw)

    D = f'maps/showcase/{M}.utcm/map.json'
    new = True
    for attempt in range(60):  # a fresh server checks the package first
        try:
            c.call('create_map', id=M, name='Canyon Bench', size=SIZE, biome='charred', folder='showcase')
            break
        except RuntimeError as error:
            if 'already exists' in str(error):
                new = False
                break
            if 'check' not in str(error):
                raise
            time.sleep(2)
    setup = [
        {'op': 'set', 'document': D, 'pointer': '/playerStarts', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/entities', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/playable',
         'value': {'x': BORDER, 'z': BORDER, 'width': SIZE - 2 * BORDER, 'height': SIZE - 2 * BORDER}},
    ]
    if new:
        setup.append({'op': 'set', 'document': D, 'pointer': '/landscape',
                      'value': {'environment': {'hour': 16.5, 'playing': False}}})
    c.call('edit', label='No starts yet; the playable area; late afternoon', commands=setup)
    whole = {'from_': [-15.9, -15.9], 'to': [SIZE + 15.9, SIZE + 15.9]}
    blocks('flat')
    columns = (SIZE + 2 * HALO) // 4 + 1
    c.call('map_shape', map=M, op='set', **{'from': [-HALO, -HALO]}, values=[[0] * columns] * columns)
    blocks('level', level=2, **whole)

    def box(a, b, z):
        return {'from_': [a * 4 + 0.1, z * 4 + 0.1], 'to': [b * 4 + 3.9, z * 4 + 3.9]}

    # Each view's columns at their levels, the water painted deep.
    for view, (_, _, _, levels) in SPOTS.items():
        for kind, level in levels.items():
            if level == 2:
                continue
            for a, b, z in runs(view, kind):
                blocks('level', level=level, **box(a, b, z))
                if kind == 'w':
                    blocks('paint', kind='deep', **box(a, b, z))
                elif level >= MASS_LEVEL:
                    blocks('paint', kind='rock', **box(a, b, z))
    for z, first in A_MESA:
        blocks('level', level=A_MESA_LEVEL, **box(first, A_MESA_EAST, z))
        blocks('paint', kind='rock', **box(first, A_MESA_EAST, z))
    for x, z, corner in [c for spot in SPOTS.values() for c in spot[2]] + A_MESA_CUTS:
        near = [x * 4 + (3.0 if 'e' in corner else 1.0), z * 4 + (3.0 if 's' in corner else 1.0)]
        blocks('cut', to=[x * 4 + 2.0, z * 4 + 2.0], corner=near)
    # A's hill: the shelf's ground rises to the plateau with no wall.
    print(blocks('slope', points=outline('a', 'h'), fill=True))

    S = f'maps/showcase/{M}.utcm/scenery.json'
    c.call('edit', label='The rock masses and the plants', commands=[
        {'op': 'set', 'document': S, 'pointer': '/objects', 'value': [
            {'id': f'mass.{k}', 'asset': asset, 'x': round(x, 2), 'z': round(z, 2),
             'elevation': level * 3.0 - (SINK if sink is None else sink),
             'heightMode': 'absolute', 'yaw': round(math.radians(yaw), 4), 'scale': scale,
             'tint': MASS_TINT}
            for k, (asset, x, z, yaw, scale, level, _, _, sink) in enumerate(MASSES)] + [
            {'id': f'plant.{k}', 'asset': f'scenery.charred-{piece}', 'x': x, 'z': z,
             'elevation': 0.0, 'heightMode': 'terrain', 'yaw': yaw, 'scale': scale}
            for k, (piece, x, z, yaw, scale) in enumerate(PLANTS)]},
    ])
    # The ground mounded up behind each mass.
    for stroke in mounds():
        c.call('map_shape', map=M, op='raise', points=stroke, radius=MOUND_REACH,
               falloff=MOUND_FALLOFF, amount=MOUND)
    c.call('map_shape', map=M, op='roughen', points=B_ROUGH_STROKE, radius=B_ROUGH_REACH,
           falloff=0.5, amount=B_ROUGH, seed=7)
    print(c.call('map_place', map=M, kind='start', x=38.5, z=222.5))
    print(c.call('map_place', map=M, kind='start', x=222.5, z=46.5))
    print(c.call('problems'))
    print(c.call('save', force=True))

    # The ground and the grass, painted from what the blocks made.
    heights, water, span = saved_grids()
    ground, blades = cover(heights, water, span)
    c.call('edit', label='Paint the ground', commands=[
        {'op': 'grid', 'document': f'maps/showcase/{M}.utcm/terrain/ground.grid', 'element': 'u8',
         'width': span, 'height': span, 'bytes': base64.b64encode(bytes(ground)).decode()},
    ])
    c.call('edit', label='Paint grass', commands=[
        {'op': 'grid', 'document': f'maps/showcase/{M}.utcm/terrain/grass-cover.grid', 'element': 'u8',
         'width': span, 'height': span, 'bytes': base64.b64encode(bytes(blades)).decode()},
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
