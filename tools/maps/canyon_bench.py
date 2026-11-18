"""Authors Canyon Bench, the bench of the Charred biome's cliffs (D125), through the editor's
MCP tools. History: Charred, its atmospheres, ground layers, grass kinds, detail sets and cliff
kit are deleted (D170); the map stands on wood-grave, so a re-run lays its layout with
wood-grave's layers and none of Charred's details. It holds the two reference compositions (`../UnderTheCanopy-refs/charred/`), each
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

Three detail spots stand on the same plateau, away from both, each framed by its own
closer view:

- **C, the pit** (target-c, west): a pit two levels deep in flat ground, its floor dry
  sand: a straight back wall, a straight west wall, a diagonal east wall, and its floor
  running on towards the camera into a low court that a hill (D128) leaves southwards.
- **D, the pool's head** (target-d, south): a pool two levels down whose head is a notch
  three blocks wide (where the spike cluster stands in the water); it widens diagonally to
  the west, and its east bank ends in a nose.
- **E, the shallows** (target-e, north-west), seen from the south-south-west, towards the
  sun, so shadows fall towards the camera as its reference's do: the plateau in front ends
  in a one-level edge whose cliff faces away from the camera and runs south and south-east
  in steps; beyond it a sandy flat with a thin sheet of shallow water running south across
  it to the edge's foot; where the edge ends in the north-west the flat rises to the
  plateau as a hill.

Everything else is a level-2 plateau; both starts stand on it, out of the views.

The ground and the grass are painted from the levels (`terrain/paint.grid`,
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
M = 'test-details'
SIZE = 256
BORDER = 12
HALO = 16
PACKAGE = os.path.join(ROOT, 'base', 'maps', 'test', f'{M}.utcm')

# The capture views matching the references (`canopy shot`): focus x, z (cells), zoom (1 =
# the game's default distance; play and the editor stop at 0.309), yaw (degrees, 0 looks
# north, 90 west), pitch (degrees below the horizon), the lens (vertical degrees at 16:9;
# the game's when absent), the hour and optionally the `atmosphere` the view is shot in
# (the map's own when absent). `ground` is the height of the ground at the focus, which
# the camera stands on: the layout below is projected through it, so the focus must lie on
# flat ground of that height, a whole cell clear of any rim (the drawn ground's rim vertex
# is already down the wall), or over deep water, where the camera stands at height 0. A's
# focus is over the canyon's water: the same eye and direction as its first camera
# (79.0, 98.6, zoom 0.32 on the plateau at 6 m), whose focus the water has since taken.
# E looks a little east of north (yaw -16), into the sun, so its shadows fall towards the
# viewer as its reference's do; its focus stands on the flat at the foot of the edge.
# B is shot under its own sun from behind the camera, C, D and E under the low sun (D134,
# D135).
VIEWS = {
    'a': {'camera': (79.422, 95.162, 0.34705, -7), 'pitch': 60, 'fov': 16, 'hour': 16.5,
          'size': '1586x1708', 'ground': 0.0},
    'b': {'camera': (184, 204, 0.32, 0), 'pitch': 46, 'fov': 16, 'hour': 16.5,
          'size': '2000x1704', 'ground': 6.0},
    'c': {'camera': (32.9, 149.05, 0.2367, 0), 'pitch': 46, 'fov': 16, 'hour': 16.5,
          'size': '2000x1423', 'ground': 0.0},
    'd': {'camera': (113.7, 191.6, 0.32, 0), 'pitch': 46, 'fov': 16, 'hour': 16.5,
          'size': '2000x1575', 'ground': 0.0},
    'e': {'camera': (49.25, 36.0, 0.2123, -16), 'pitch': 50, 'fov': 16, 'hour': 16.5,
          'size': '1848x1512', 'ground': 3.0},
    'f': {'camera': (215.35, 90.06, 0.43, -55), 'pitch': 46, 'fov': 16, 'hour': 16.5,
          'size': '1837x1290', 'ground': 12.0},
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
# B's shade: the reference lies in the shade of a tall mass off its frame to the south-west,
# all but a lit sliver at the far left. Under B's own sun (from the south-west) that is a
# wall at the top level along the map's south border, behind and below the camera:
# (first column, last column, block row) runs, the near row only outside the frame's
# bottom edge, with a great dome on its west part for the shade's far reach.
B_SHADE = [(35, 43, 62), (48, 49, 62), (35, 49, 63)]
B_SHADE_LEVEL = 15
B_BLOCKS = [
    '...TTTTTTTTTTTTTTTTTT',  # 40  z 160
    '...TTTTTTTTTTTTTTTTTT',  # 41
    '...TTTTTTTTTTTTTTTTTT',  # 42
    '...TTTTTwwwEEEEEEEEEE',  # 43  z 172: the pool's far end under the two walls
    '...TTTTwwwwwwwEEEEEEE',  # 44
    '...TTTwwwwwwwwEEEEEEE',  # 45  z 180
    '...TTTwwwwwwwwEEEEEEE',  # 46
    '...TTTwwwwwwwwEEEEEEE',  # 47  z 188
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
    (45, 43, 'se'), (49, 43, 'sw'), (44, 44, 'se'), (43, 47, 'se'),
    (48, 48, 'nw'), (42, 49, 'sw'), (43, 49, 'nw'), (44, 49, 'ne'), (47, 49, 'nw'),
    (47, 53, 'sw'),
]

# The tall mass's top is broken rock, not a table: one Roughen stroke (D122) over its inner
# corners, B_ROUGH centimetres at most, a narrow brush that leaves its rim's corners (which
# its foot shares) alone.
B_ROUGH, B_ROUGH_REACH = 160, 0.5
B_ROUGH_STROKE = [[168, 164], [232, 164], [232, 168], [168, 168], [168, 172], [180, 172],
                  [176, 176], [168, 176], [168, 180], [172, 180], [172, 184], [168, 184],
                  [168, 188], [172, 188], [168, 192]]
# Columns this high are rock masses standing in for the big models: closed rock, their tops
# painted rock.
MASS_LEVEL = 5

C = Frame(VIEWS['c'])

# Spot C's blocks from column C_ORIGIN: `f` the pit's dry floor two levels down (level 0),
# `h` the hill (D128) out of its court's south end, out of the frame. The pit: its back
# wall two blocks long, its west wall straight for three and a diagonal out to the front
# (where the low sun reaches the floor, as in the reference), its east wall a diagonal, a
# straight block and two diagonals; from the fifth row its floor is a court running off
# the frame on both sides and towards the camera.
C_ORIGIN = (4, 37)
C_BLOCKS = [
    '...ff......',  # 37  z 148: the back wall
    '...fff.....',  # 38
    '...fff.....',  # 39
    '...ffff....',  # 40
    'fffffffffff',  # 41  z 164: the court; the west promontory's front edge
    'fffffffffff',  # 42
    'fffffffffff',  # 43
    'fffffffffff',  # 44
    'hhhhhhhhhhh',  # 45  z 180: the hill up to the plateau, out of the frame
    'hhhhhhhhhhh',  # 46
    'hhhhhhhhhhh',  # 47
    'hhhhhhhhhhh',  # 48
]
C_CUTS = [(9, 37, 'sw'), (10, 39, 'sw'), (11, 40, 'sw'), (6, 40, 'se')]

D = Frame(VIEWS['d'])

# Spot D's blocks from column D_ORIGIN: `w` the pool two levels down. Its head is a notch
# three blocks wide; the west shore steps out once (a cut) and ends in a nose, in front of
# which the pool runs on west; the east bank swings out south-east and the pool opens east
# behind it.
D_ORIGIN = (23, 47)
D_BLOCKS = [
    '....www......',  # 47  z 188: the notch's back
    '....www......',  # 48
    '....www......',  # 49
    '...wwww......',  # 50
    'wwwwwww......',  # 51  z 204: the west bank's front, the east bank's nose
    'wwwwwwwwwwwww',  # 52  z 208: the east bank's south rim
    'wwwwwwwwwwwww',  # 53
    'wwwwwwwwwwwww',  # 54
    'wwwwwwwwwwwww',  # 55  z 220, out of the frame
]
D_CUTS = [(26, 49, 'se'), (30, 51, 'sw')]

E = Frame(VIEWS['e'])

# Spot E's blocks from column E_ORIGIN: `1` the sandy flat a level under the plateau, `h`
# the hill (D128) that joins the two with no wall north-west of the edge's end. The edge
# starts at the hill's east end and runs south, two diagonals and south again, its cliff
# facing east, away from the camera.
E_ORIGIN = (6, 2)
E_BLOCKS = [
    '11111111111111',  # 2   z 8
    '11111111111111',  # 3
    '11111111111111',  # 4
    '11111111111111',  # 5
    'hhhh1111111111',  # 6   z 24: the hill is deeper in the west
    'hhhhhh11111111',  # 7
    'hhhhhh11111111',  # 8   z 32
    '......11111111',  # 9   z 36: the edge starts (the view's focus stands at its foot)
    '.......1111111',  # 10
    '........111111',  # 11  z 44
    '........111111',  # 12
    '........111111',  # 13  z 52, out of the frame
]
E_CUTS = [(12, 10, 'ne'), (13, 11, 'ne')]
# E's shallows, in its reference's pixels (on the flat, 3 m): the thin sheet running down
# the flat (cells painted shallow along it, E_STREAM_REACH cells each side), and where it
# spreads among the reeds at the edge's foot.
E_STREAM = [(1130, -60), (1170, 60), (1240, 200), (1340, 320), (1420, 420), (1480, 520), (1490, 620),
            (1470, 720), (1430, 800), (1400, 880)]
E_SPREAD = [(1400, 880), (1500, 940), (1620, 1000), (1700, 1120), (1790, 1250), (1900, 1400)]
E_STREAM_REACH, E_SPREAD_REACH = 0.7, 1.3

F = Frame(VIEWS['f'])

# Spot F's blocks from column F_ORIGIN, made from a circle: `m` the round mesa three levels
# over the dunes (level 4), its columns those whose centre lies within F_RADIUS metres of
# F_CENTRE, its convex corners cut by the Round tool; `1` the dune ground round it (level 1),
# reaching well past the frame so its edge stays out of sight. F looks north-east (yaw -55)
# so the sun comes from behind its left shoulder, as the reference's shadows fall. The mesa's
# far half reaches F_FAR_STRETCH times further along F_FAR (away from the camera), since
# its top falls away there (`f_tilt`) and the lower rim shows nearer on screen.
F_CENTRE, F_RADIUS = (220.0, 84.0), 24.0
F_FAR, F_FAR_STRETCH = (0.82, -0.58), 1.25
# F's shade: the reference's broad soft shade over the mesa's far right and the dunes beyond
# is cast from beyond its frame. Under F's sun (D152) that is a wall near the top level in
# the halo east of the map, behind the frame's far edge where the camera cannot see it:
# (first column, last column, block row) runs.
F_SHADE = [(67, 67, z) for z in range(11, 22)]
F_SHADE_LEVEL = 13
F_ORIGIN, F_COLUMNS, F_ROWS = (44, 6), 24, 28


def f_reach(dx, dz):
    """How far (metres, the far half shrunk by F_FAR_STRETCH) an offset from F_CENTRE lies."""
    far = dx * F_FAR[0] + dz * F_FAR[1]
    across = -dx * F_FAR[1] + dz * F_FAR[0]
    return math.hypot(far / F_FAR_STRETCH if far > 0 else far, across)


# F's two natural hills (D128 slopes, no wall) where the reference's mesa runs down into the
# dunes, on its right and its far side: (character, bearing in degrees from +x towards +z,
# half its width in degrees). Each reaches from F_HILL[0] metres inside the rim to F_HILL[1]
# outside it, two blocks a level across.
F_HILLS = [('h', 61.0, 17.0), ('g', -6.0, 17.0)]
F_HILL = (6.0, 15.0)


def f_blocks():
    """F's rows: the mesa's columns, less any with a single mesa neighbour (a spur), and the
    hills' columns."""
    def reach(i, j):
        return f_reach((F_ORIGIN[0] + i) * 4 + 2 - F_CENTRE[0], (F_ORIGIN[1] + j) * 4 + 2 - F_CENTRE[1])

    def bearing(i, j):
        return math.degrees(math.atan2((F_ORIGIN[1] + j) * 4 + 2 - F_CENTRE[1], (F_ORIGIN[0] + i) * 4 + 2 - F_CENTRE[0]))

    mesa = {(i, j) for i in range(F_COLUMNS) for j in range(F_ROWS) if reach(i, j) < F_RADIUS}
    mesa = {(i, j) for i, j in mesa
            if sum((i + di, j + dj) in mesa for di, dj in ((1, 0), (-1, 0), (0, 1), (0, -1))) > 1}
    hills = {}
    for i in range(F_COLUMNS):
        for j in range(F_ROWS):
            for char, towards, half in F_HILLS:
                if (abs((bearing(i, j) - towards + 180) % 360 - 180) <= half
                        and F_RADIUS - F_HILL[0] <= reach(i, j) < F_RADIUS + F_HILL[1]):
                    hills[i, j] = char
    return [''.join(hills.get((i, j), 'm' if (i, j) in mesa else '1') for i in range(F_COLUMNS))
            for j in range(F_ROWS)]


F_BLOCKS = f_blocks()
F_CUTS = []

# Each view's block map: its origin (block x, z), rows, cuts and each character's level.
SPOTS = {
    'a': (A_ORIGIN, A_BLOCKS, A_CUTS, {'.': 2, '1': 1, 'h': 1, 'w': 0}),
    'b': (B_ORIGIN, B_BLOCKS, B_CUTS, {'.': 2, 'w': 0, 'p': 3, 'T': 6, 'E': 15}),
    'c': (C_ORIGIN, C_BLOCKS, C_CUTS, {'.': 2, 'f': 0, 'h': 0}),
    'd': (D_ORIGIN, D_BLOCKS, D_CUTS, {'.': 2, 'w': 0}),
    'e': (E_ORIGIN, E_BLOCKS, E_CUTS, {'.': 2, '1': 1, 'h': 1}),
    'f': (F_ORIGIN, F_BLOCKS, F_CUTS, {'1': 1, 'm': 4, 'h': 4, 'g': 4}),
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


def hash2(ix, iz, seed):
    h = (ix * 374761393 + iz * 668265263 + seed * 2147483647) & 0xFFFFFFFF
    h = ((h ^ (h >> 13)) * 1274126177) & 0xFFFFFFFF
    return ((h ^ (h >> 16)) & 0xFFFF) / 65535.0


def rock(piece, x, z, yaw=0, scale=1.0, at=6.0, back=None, ridge=None, lean=(0.0, 0.0),
         ground=False, loose=False):
    """A rock piece (scenery.charred-<piece>): yaw in degrees, its origin at height `at`
    (metres; over the ground under it with `ground`), `lean` its pitch and roll (radians).
    `back` is the bearing (degrees, 0 north, 90 east) of the ground behind a mass, which
    rises against it as a mound; masses naming the same `ridge` share one mound running
    behind them all. A `loose` stone gives way to a plant standing in its place."""
    return {'piece': piece, 'x': round(x, 2), 'z': round(z, 2), 'yaw': yaw, 'scale': round(scale, 2),
            'at': round(at, 2), 'back': back, 'ridge': ridge, 'lean': lean, 'ground': ground,
            'loose': loose}


# The rock pieces sink by their own origin (D136): a piece placed at its ground's height
# stands a metre in it, a plate a few centimetres. Behind and beside a mass the ground
# rises against it with the Shape tool (D122): one raise stroke along an arc round its
# back, MOUND centimetres high at the arc and gone MOUND_REACH blocks from it.
MOUND, MOUND_REACH, MOUND_FALLOFF = 150, 1.5, 0.85
# No mound within this reach (metres) of the canyon head's taper: its corners stand at the
# water and cannot rise, so a mound beside them would leave a pit behind the head.
MOUND_CLEAR = (70.0, 74.0, 5.0)
# Each mounded mass's footprint radius (metres at scale 1).
MASS_RADIUS = {'mass-dome-a': 5.0, 'mass-dome-b': 4.4, 'mass-dome-c': 3.3, 'mass-dome-d': 3.4}
# The plates' sizes across, and the large plates' tops over their origins (metres at scale 1).
PLATE = {'slab-a': 6.0, 'slab-b': 4.8, 'slab-c': 2.4, 'slab-d': 2.0, 'slab-e': 1.6}
PLATE_TOP = {'slab-a': 0.32, 'slab-b': 0.24}
# The height canyon boulders and pool spires are placed at: their feet on the bed, the
# waterline a little under their origin.
WADE = 0.3


def plates(line, top, seed, rows=2, size=(1.15, 1.45), over=0.5, bits=2, step=5.2):
    """The fallen plates along a rim: `line` (world points) runs with the land on its
    right, `top` is the land's height. The first row lies on the rim, each plate out over
    it by `over` metres, turned and tilted a little; further rows lie behind, smaller,
    lower and with gaps, and `bits` small plates lie strewn behind each. Where the rim
    turns round the land's corner, one more plate lies on the corner."""
    out = []
    n = 0
    spans = [(p, q, math.hypot(q[0] - p[0], q[1] - p[1])) for p, q in zip(line, line[1:])]
    for k, ((x0, z0), (x1, z1), length) in enumerate(spans):
        tx, tz = (x1 - x0) / length, (z1 - z0) / length
        nx, nz = -tz, tx
        count = max(1, round(length / step))
        spots = [((j + 0.5) * length / count, nx, nz) for j in range(count)]
        if k + 1 < len(spans):
            (_, _), (x2, z2), after = spans[k + 1]
            ux, uz = (x2 - x1) / after, (z2 - z1) / after
            if tx * uz - tz * ux > 0.3:
                # The rim turns round the land's corner: one plate on the corner itself.
                bx, bz = nx - uz, nz + ux
                norm = math.hypot(bx, bz)
                spots.append((length, bx / norm, bz / norm))
        for along, px, pz in spots:
            n += 1

            def r(j):
                return hash2(n, j, seed)
            reach = -over
            for row in range(rows):
                piece = 'slab-a' if r(20 + row) < 0.55 else 'slab-b'
                scale = (size[0] + (size[1] - size[0]) * r(30 + row)) * (0.85 if row else 1.0)
                across = PLATE[piece] * scale
                centre = reach + across / 2 + (r(40 + row) - 0.5) * 0.5
                reach += across * 0.8
                if row and r(50 + row) < 0.3:
                    continue
                slide = along + (r(60 + row) - 0.5) * (2.0 if row else 0.6)
                yaw = math.degrees(math.atan2(tx, tz)) + 90 * int(r(70 + row) * 4) + (r(80 + row) - 0.5) * 30
                out.append(rock(piece, x0 + tx * slide + px * centre, z0 + tz * slide + pz * centre, round(yaw),
                                scale, top + 0.02 + 0.1 * r(90 + row) - 0.05 * row,
                                lean=(round((r(91 + row) - 0.5) * 0.06, 3), round((r(92 + row) - 0.5) * 0.06, 3))))
            for j in range(bits):
                piece = ('slab-c', 'slab-d', 'slab-e')[int(r(100 + j) * 2.99)]
                slide = along + (r(110 + j) - 0.5) * length / count * 1.5
                back = reach + 0.3 + r(120 + j) * 4.5
                out.append(rock(piece, x0 + tx * slide + px * back, z0 + tz * slide + pz * back,
                                round(r(130 + j) * 360), 0.8 + 0.8 * r(140 + j), 0.0, ground=True, loose=True))
    return out


def strewn(spots, count, seed, reach=1.6, size=(0.8, 1.6)):
    """`count` small plates strewn on the ground round the `spots` (world points)."""
    out = []
    for j in range(count):
        x, z = spots[j % len(spots)]
        turn, far = hash2(j, 1, seed) * math.tau, reach * math.sqrt(hash2(j, 2, seed))
        piece = ('slab-c', 'slab-d', 'slab-e')[int(hash2(j, 3, seed) * 2.99)]
        out.append(rock(piece, x + far * math.sin(turn), z + far * math.cos(turn), round(hash2(j, 4, seed) * 360),
                        size[0] + (size[1] - size[0]) * hash2(j, 5, seed), 0.0, ground=True, loose=True))
    return out


def boulder(piece, px, py, yaw, scale):
    """A boulder of view A's canyon by where its foot shows in the reference (pixels)."""
    return rock(piece, *A.at(px, py, 0.0), yaw, scale, WADE)


def dome(piece, px, py, yaw, scale, back=None, ridge=None):
    """A dome on view A's plateau by where its foot shows in the reference (pixels)."""
    return rock(piece, *A.at(px, py, 6.0), yaw, scale, back=back, ridge=ridge)


# The rock placed by hand (D136's pieces): red sandstone domes and the great overhang,
# grey slate spikes and shards, pale fallen plates.
ROCKS = [
    # A: three domes on the plateau round the canyon's head, the big one over the water's
    # end; the twin-lobed dome on the left bank's diagonal edge, its water side over the
    # wall, and the chunk under it.
    dome('mass-dome-d', 225, 175, 0, 1.15, back=350),
    dome('mass-dome-c', 480, 140, 0, 1.3),
    dome('mass-dome-b', 740, 330, -23, 1.1, back=40),
    rock('mass-dome-a', 72.2, 99.4, 0, back=280, ridge='bank'),
    rock('mass-dome-c', 75.3, 106.5, 80, 1.0, back=250, ridge='bank'),
    # A: rock along the left bank's rim, where the reference's rim is rock rather than
    # the rim's pale plates: between the head and the central mass, and just under it.
    dome('mass-dome-d', 340, 480, 50, 0.85),
    dome('mass-dome-b', 450, 640, 60, 0.85),
    dome('mass-dome-d', 790, 1260, 60, 0.75),
    # A: the boulders at the foot of the shelf's shore, standing in the water: they narrow
    # the pinch and carry the waterline in from the shelf's rim.
    boulder('mass-dome-c', 950, 835, 20, 0.7),
    boulder('mass-dome-d', 1150, 915, 0, 0.85),
    boulder('mass-dome-c', 1250, 1115, 40, 0.75),
    boulder('mass-dome-d', 1480, 1400, 30, 0.95),
    boulder('mass-dome-c', 1500, 1620, 70, 0.7),
    # B: the great overhang, T's face over the pool's west shore, its brow out east; the
    # great arch from wall E, its foot on the pool's bed and its roof over the notch.
    rock('mass-overhang', 172.0, 196.0, 0, 1.2),
    rock('mass-arch', 190.5, 188.0, -20, 1.15, 0.0),
    # B: a great dome and great spikes on the shade wall, out of the frame (west of its
    # bottom-left corner), whose shadows reach the promontory's far rim.
    rock('mass-dome-a', 165.0, 253.0, 0, 2.2, B_SHADE_LEVEL * 3.0),
    rock('spikes-great', 173.0, 255.5, 0, 0.95, B_SHADE_LEVEL * 3.0),
    # C: slate spires on the court at the foot of the pit's east wall.
    rock('shard-c', 40.4, 159.1, 0, 2.2, 0.0),
    rock('spikes-b', 42.0, 159.7, 30, 0.8, 0.0),
    rock('shard-a', 43.7, 161.5, 90, 1.3, 0.0),
    # D: the great spikes filling the notch's head, standing in the pool, their back on
    # the plateau; lower spikes and a shard widen their foot; a spire in the water at each
    # bank's front corner; two flat stones back on the plateau.
    rock('spikes-great', 115.0, 190.5, 0, 1.0, WADE),
    rock('spikes-a', 116.4, 185.2, 150, 1.0),
    rock('spikes-a', 119.8, 191.0, 60, 1.1),
    rock('spikes-b', 110.5, 190.0, -30, 0.9),
    rock('spikes-b', 110.3, 192.6, 20, 1.1, WADE),
    rock('shard-a', 118.9, 193.6, 200, 2.0, WADE),
    rock('shard-c', 101.6, 205.6, 0, 2.4, WADE),
    rock('shard-a', 122.4, 207.6, 140, 1.6, WADE),
    rock('slab-d', 106.3, 184.9, 15, at=0.0, ground=True),
    rock('slab-e', 104.8, 187.4, 110, at=0.0, ground=True),
    # E: the stack of plates at the head of the edge, and loose stones on the hill.
    rock('slab-b', 47.0, 36.2, 30, 0.8),
    rock('slab-b', 47.0, 36.2, 190, 0.7, 6.25),
    rock('slab-c', 47.3, 36.0, 100, 1.2, 6.45),
    rock('slab-c', 39.0, 31.2, 20, at=0.0, ground=True),
    rock('slab-d', 41.3, 30.6, 75, at=0.0, ground=True),
    rock('slab-e', 43.2, 31.5, -30, at=0.0, ground=True),
    rock('slab-c', 42.2, 32.4, 140, 0.8, at=0.0, ground=True),
    # F: lumpy rocks on the mesa's west cliff just under its rim, and a tall knob on the
    # sloping ground at the rim's north-west.
    rock('mass-knob', 219.5, 59.5, 20, 1.6, at=0.0, ground=True),
    rock('mass-dome-b', 211.0, 60.1, 30, 1.0, 10.0),
    rock('mass-dome-c', 203.7, 64.4, 70, 1.1, 10.0),
    rock('mass-dome-d', 198.8, 69.9, 10, 1.1, 10.0),
    rock('mass-dome-c', 195.6, 76.6, 50, 1.0, 9.5),
    rock('mass-dome-b', 194.6, 81.9, 80, 0.9, 8.5),
]
# The plates along the rims of C, D and E (each line with the land on its right): wide
# cracked plates reaching well back from the rim, with fragments strewn behind them.
ROCKS += plates([(60, 164), (48, 164), (40, 156), (40, 152), (36, 148), (28, 148), (28, 160), (24, 164), (8, 164)],
                6.0, 31, size=(0.9, 1.2), step=4.2)
ROCKS += plates([(108, 188), (108, 196), (104, 200), (104, 204), (92, 204), (92, 220)], 6.0, 41, rows=3)
ROCKS += plates([(140, 208), (124, 208), (120, 204), (120, 188)], 6.0, 43)
ROCKS += plates([(39, 34), (47.5, 36), (48, 40), (56, 48), (56, 58)], 6.0, 51, rows=1, size=(0.85, 1.1), bits=1)
# Fragments right of C's pit and behind D's west bank, E's court of pebbles on the flat.
ROCKS += strewn([(40.2, 146.5), (44.2, 148.7), (46.0, 150.4), (42.4, 147.4)], 16, 33, size=(0.5, 1.0))
ROCKS += strewn([(101.2, 186.8), (105.6, 186.8), (103.5, 189.0), (107.5, 188.5)], 16, 43, size=(0.5, 1.0))
ROCKS += strewn([(50.0, 28.0), (55.1, 32.7), (52.7, 36.3), (49.0, 32.7), (52.0, 31.5)], 24, 53, reach=2.2,
                size=(0.35, 0.7))


# The small plants and dead wood (scenery.charred-<piece>), standing on the ground: (piece,
# x, z, yaw in radians, scale). Where a reference shows a plant, the nearest piece stands
# there; the rest keep to how the references dress such ground: rosettes at rock feet and
# along rims in twos and threes, spear leaves in pairs against rock, bushes at grass
# edges, dead wood alone on open sand, pale dry ferns on open sand and between the plates,
# thorn reeds at a wall's foot and in the shallows, groups well apart, open sand almost
# bare.
PLANTS = [
    # A, left bank: a bush at the head, dead wood on the open sand, two small tufts beside
    # the central mass and three dark ones down the rim under it.
    ('sage-bush', 75.4, 73.2, -3.006, 1.0),
    ('dead-bush', 61.7, 88.1, 3.016, 1.0),
    ('twigs', 62.7, 89.4, 0.681, 0.9),
    ('rosette', 64.1, 97.9, 0.069, 0.7),
    ('rosette', 66.7, 97.8, 0.511, 0.65),
    ('rosette', 75.1, 111.4, -0.102, 0.95),
    ('rosette', 75.2, 114.0, -2.664, 1.1),
    ('rosette', 74.2, 116.5, -0.672, 0.9),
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
    # C: dead wood on the plateau's sand, pale ferns left of the pit, thin thorn spikes on
    # the pit's floor and reeds on the court in front of it.
    ('twigs', 41.0, 144.2, -0.06, 0.9),
    ('dead-bush', 19.0, 145.4, 1.74, 0.9),
    ('dry-fern', 23.7, 148.7, 0.4, 1.0),
    ('dry-fern-small', 23.1, 150.2, 2.1, 1.0),
    ('dry-fern', 24.9, 148.1, -1.2, 0.9),
    ('dry-fern-small', 22.0, 147.6, 1.3, 1.1),
    ('thorn-reeds-thin', 36.9, 154.7, 0.3, 1.0),
    ('thorn-reeds-thin', 38.8, 155.6, 2.2, 0.85),
    ('thorn-reeds-thin', 36.3, 159.1, -1.1, 1.05),
    ('thorn-reeds', 32.9, 160.7, -2.48, 0.9),
    ('thorn-reeds-bulb', 34.0, 161.3, 1.2, 0.8),
    # D: pale ferns on both banks' plates, a shrub and twigs back on the plateau.
    ('dry-fern', 107.0, 190.1, -0.96, 1.4),
    ('dry-fern', 104.5, 192.1, -0.67, 1.5),
    ('dry-fern-small', 103.2, 190.9, 2.0, 1.4),
    ('dry-fern', 101.7, 194.6, 2.68, 1.4),
    ('dry-fern', 99.7, 199.5, 0.23, 1.5),
    ('dry-fern', 123.4, 195.1, 2.6, 1.4),
    ('dry-fern', 126.1, 199.2, 1.14, 1.5),
    ('dry-fern-small', 125.2, 201.2, 1.28, 1.4),
    ('dry-fern', 125.2, 203.3, 0.36, 1.4),
    ('dry-fern', 129.2, 206.2, 2.85, 1.45),
    ('dry-shrub', 109.4, 178.1, -1.45, 0.9),
    ('twigs', 98.2, 184.2, 0.39, 0.9),
    # E: pale ferns behind the edge's plates, thorn reeds at the edge's foot and in the
    # shallows, a bush and dead wood on the flat.
    ('dry-fern', 45.9, 42.1, 0.46, 1.0),
    ('dry-fern-small', 47.7, 42.0, 1.88, 1.0),
    ('dry-fern', 48.1, 43.7, -1.03, 1.05),
    ('dry-fern', 48.7, 45.2, 0.68, 0.9),
    ('thorn-reeds-thin', 49.3, 36.7, 0.5, 0.9),
    ('thorn-reeds-bulb', 50.3, 37.3, 2.4, 0.9),
    ('thorn-reeds', 53.1, 39.3, -0.7, 0.9),
    ('thorn-reeds-thin', 53.5, 40.6, 1.6, 1.0),
    ('thorn-reeds', 57.6, 41.2, 2.9, 1.0),
    ('thorn-reeds-bulb', 57.9, 42.4, -2.0, 0.85),
    ('thorn-reeds', 57.7, 46.5, 0.9, 1.05),
    ('sage-bush', 49.2, 22.2, -1.79, 0.9),
    ('dry-shrub', 63.8, 29.0, 2.84, 0.9),
    ('branch', 42.0, 24.5, 2.72, 1.0),
    # F: a trail of vines over the mesa's near edge, bushes at its near rim and on the low
    # ground round it.
    ('vine', 205.0, 86.4, -0.4, 1.0),
    ('vine', 203.6, 89.6, -0.3, 0.9),
    ('vine', 202.4, 92.4, -0.6, 0.8),
    ('sage-bush', 213.4, 103.8, 1.2, 1.0),
    ('dry-shrub', 211.8, 102.4, -0.7, 0.9),
    ('dry-shrub', 220.7, 48.9, 0.4, 1.0),
    ('sage-bush', 191.9, 80.6, 2.1, 0.9),
    ('dead-bush', 252.9, 100.7, -1.9, 1.0),
    ('dry-fern-small', 231.3, 85.4, 0.8, 0.9),
]
# A loose stone gives way to a plant standing in its place (a plant on a plate stands on it).
ROCKS = [r for r in ROCKS if not (r['loose'] and any(
    math.hypot(r['x'] - x, r['z'] - z) < 0.5 * PLATE[r['piece']] * r['scale'] + 0.9 for _, x, z, _, _ in PLANTS))]


def mounds():
    """The raise strokes (world points) of the mounds: one for each ridge, along the arcs
    behind its masses, in their order."""
    ridges = {}
    for k, r in enumerate(ROCKS):
        if r['back'] is None:
            continue
        reach = 0.85 * r['scale'] * MASS_RADIUS[r['piece']]
        arc = [[round(r['x'] + reach * math.sin(math.radians(r['back'] + turn)), 2),
                round(r['z'] - reach * math.cos(math.radians(r['back'] + turn)), 2)] for turn in (-60, 0, 60)]
        cx, cz, clear = MOUND_CLEAR
        ridges.setdefault(r['ridge'] or k, []).extend(
            p for p in arc if math.hypot(p[0] - cx, p[1] - cz) > clear)
    return list(ridges.values())


def placed():
    """The map's scenery objects: the rock, then the plants."""
    out = []
    for k, r in enumerate(ROCKS):
        o = {'id': f'rock.{k}', 'asset': f"scenery.charred-{r['piece']}", 'x': r['x'], 'z': r['z'],
             'elevation': r['at'], 'heightMode': 'terrain' if r['ground'] else 'absolute',
             'yaw': round(math.radians(r['yaw']), 4), 'scale': r['scale']}
        if r['lean'][0]:
            o['pitch'] = r['lean'][0]
        if r['lean'][1]:
            o['roll'] = r['lean'][1]
        out.append(o)
    for k, (piece, x, z, yaw, scale) in enumerate(PLANTS):
        o = {'id': f'plant.{k}', 'asset': f'scenery.charred-{piece}', 'x': x, 'z': z,
             'elevation': 0.0, 'heightMode': 'terrain', 'yaw': yaw, 'scale': scale}
        # A plant on a plate stands on the plate's top.
        tops = [r['at'] + PLATE_TOP[r['piece']] * r['scale'] for r in ROCKS
                if r['piece'] in PLATE_TOP and not r['ground']
                and math.hypot(r['x'] - x, r['z'] - z) < 0.4 * PLATE[r['piece']] * r['scale']]
        if tops:
            o['elevation'], o['heightMode'] = round(max(tops), 2), 'absolute'
        out.append(o)
    return out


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
        if 'atmosphere' in v:
            cmd += ['--atmosphere', v['atmosphere']]
        cmd += a.extra
        print(' '.join(cmd))
        subprocess.run(cmd, cwd=ROOT, check=True)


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
NONE, RIM_GRASS, SHORT_GRASS, TALL_TUFTS, RIM_MEADOW, STRAW = 0, 1, 2, 3, 4, 5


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
            if wet[i]:
                out[i] = WET
                continue
            if level[i] == 0:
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


# The cells from a rim its slabs lie on in C, D and E: no grass grows through them.
SLAB_RIM = 5


def thin(x, z, share, seed):
    """Whether a cell of a thin sward carries grass: `share` of the cells do."""
    return hash2(int(math.floor(x)), int(math.floor(z)), seed) < share


def dry(x, z, share, seed):
    """A dry sward's cell: pale straw on `share` of the cells. A thin sward stands on the
    sand (where the renderer grows a painted kind thinly), a dense one (DENSE and more) on
    the grass soil, which the renderer grows a full sward on."""
    if not thin(x, z, share, seed):
        return SAND, NONE
    return (GRASS if share >= DENSE else SAND), STRAW


# The share from which a dry sward is dense.
DENSE = 0.6


# Spot C's ground in its reference's pixels: dry grass over the plateau's far left and far
# right corners; bare sand everywhere else, round the pit and on its floor.
C_SWARD = [[(-300, -300), (700, -300), (660, 150), (420, 300), (200, 340), (-300, 360)],
           [(1150, -300), (2300, -300), (2300, 300), (1700, 280), (1380, 200)]]


def c_ground(px, py, x, z, d, level):
    """The ground layer and grass kind of a dry cell of spot C, as `a_ground`."""
    if level < 2 or d < SLAB_RIM:
        return SAND, NONE
    px += (fbm(x, z, 6, 171) - 0.5) * 120
    py += (fbm(x, z, 6, 173) - 0.5) * 120
    for k, outline in enumerate(C_SWARD):
        if within(outline, px, py) and fbm(x, z, 4, 177) > 0.2:
            return dry(x, z, (0.75, 0.5)[k], 179)
    return SAND, NONE


# Spot D's ground: dry grass over the plateau behind and left of the notch, a clump right
# of the spikes and along the right edge, all of it thin within D_BARE cells of the rim;
# bare sand along the rims, round the banks' fronts and up the path on the right.
D_SWARD = [[(-300, -300), (1000, -300), (1000, 300), (880, 400), (700, 420), (560, 480),
            (300, 540), (120, 640), (-300, 680)],
           [(1250, 150), (1650, 300), (1560, 420), (1350, 330)],
           [(1780, 330), (2300, 330), (2300, 1000), (1850, 940)],
           [(1650, -300), (2300, -300), (2300, 200), (1700, 180)]]
D_BARE = 10


def d_ground(px, py, x, z, d, level):
    """The ground layer and grass kind of a dry cell of spot D, as `a_ground`."""
    if d < SLAB_RIM:
        return SAND, NONE
    px += (fbm(x, z, 6, 181) - 0.5) * 120
    py += (fbm(x, z, 6, 183) - 0.5) * 120
    for k, outline in enumerate(D_SWARD):
        if within(outline, px, py) and fbm(x, z, 4, 187) > 0.24:
            near = d < D_BARE + 4 * (fbm(x, z, 7, 185) - 0.5)
            return dry(x, z, 0.12 if near else (0.7, 0.4, 0.4, 0.4)[k], 189)
    return SAND, NONE


# Spot E's ground: dry grass over the plateau's near left, thin along its top edge, with a
# bare strip behind the slabs of its edge; the flat is sand with a few thin tufts.
E_SWARD = [(-300, 770), (240, 780), (300, 900), (420, 1000), (700, 1020), (760, 1200), (1000, 1300),
           (1300, 1400), (1400, 1800), (-300, 1800)]
E_THIN = 1000
E_TUFTS = [[(450, -300), (880, -300), (860, 160), (480, 180)],
           [(1540, 40), (1800, 40), (1820, 300), (1600, 300)],
           [(60, -300), (320, -300), (300, 80), (90, 70)]]


def e_ground(px, py, x, z, d, level):
    """The ground layer and grass kind of a dry cell of spot E, as `a_ground`."""
    px += (fbm(x, z, 6, 191) - 0.5) * 100
    py += (fbm(x, z, 6, 193) - 0.5) * 100
    if level >= 2:
        if d >= SLAB_RIM and within(E_SWARD, px, py) and fbm(x, z, 4, 197) > 0.16:
            return dry(x, z, 0.3 if py < E_THIN else 0.85, 199)
        return SAND, NONE
    if any(within(o, px, py) for o in E_TUFTS) and fbm(x, z, 3, 201) > 0.5 and thin(x, z, 0.35, 203):
        return SAND, SHORT_GRASS
    return SAND, NONE


# Spot F's ground (the biome's extra layers, D147, D150) in its reference's pixels: the mesa
# top a pale rock floor over large areas (the left, the front round the platform, the far
# band), the rocky crust in soft patches where the reference is darker (round and above its
# empty middle, a little below it, and on its right); no dust wash fits (with the floor, the
# crust and their wide fades a cell would blend too many layers), so `F_DUST` is empty; dunes round the mesa's foot and on the low ground
# right of it, fine sand where they give out.
FLOOR, FINE_SAND, DUNES, CRUST, DUST = 6, 7, 8, 11, 12
F_EDGE = 4
# The dust's washes keep this far (cells) off the rim and the crust: its fade reaches 5 m,
# and a cell reached by floor, crust, dust and the sand over the rim would blend too many.
F_DUST_EDGE = 5
F_DUST_CRUST = 9
# How far (metres) round the mesa's foot the dunes lie alone.
F_FOOT = 19.0
# The cells F paints (x0, z0, x1, z1): its dune ground and 8 cells round it.
F_BOX = (F_ORIGIN[0] * 4 - 8, F_ORIGIN[1] * 4 - 8, (F_ORIGIN[0] + F_COLUMNS) * 4 + 8,
         (F_ORIGIN[1] + F_ROWS) * 4 + 8)
F_CRUST = [[(460, 220), (700, 190), (1000, 230), (1100, 320), (1000, 450), (820, 420), (620, 440),
            (500, 450), (450, 350)],
           [(650, 560), (880, 550), (950, 630), (700, 660)],
           [(1100, 360), (1300, 330), (1520, 430), (1560, 700), (1400, 820), (1220, 720), (1100, 560)]]
F_DUST = []
F_DUNES = [(1250, -300), (2200, -300), (2200, 1600), (1250, 1600), (1500, 1100), (1650, 700), (1500, 300)]


def f_crust(px, py, x, z):
    """Whether a mesa cell lies in a patch of crust (its edge wobbling broad and slow)."""
    px, py = px + (fbm(x, z, 12, 211) - 0.5) * 160, py + (fbm(x, z, 12, 213) - 0.5) * 160
    return any(within(patch, px, py) for patch in F_CRUST)


def f_ground(px, py, x, z, d, level):
    """The ground layer and grass kind of a cell of spot F, as `a_ground`."""
    if level >= 4:
        if d >= F_EDGE:
            # The crust keeps off the hills' heads too, where the dunes come up.
            if f_reach(x - F_CENTRE[0], z - F_CENTRE[1]) < F_RADIUS - F_HILL[0] - 3 and f_crust(px, py, x, z):
                return CRUST, NONE
            wx = px + (fbm(x, z, 5, 215) - 0.5) * 120
            wy = py + (fbm(x, z, 5, 217) - 0.5) * 120
            if d >= F_DUST_EDGE and any(within(o, wx, wy) for o in F_DUST) and not any(
                    f_crust(*F.pixel(x + F_DUST_CRUST * math.cos(a), 12.0, z + F_DUST_CRUST * math.sin(a))[:2],
                            x + F_DUST_CRUST * math.cos(a), z + F_DUST_CRUST * math.sin(a))
                    for a in [k * math.pi / 8 for k in range(16)]):
                return DUST, NONE
        return FLOOR, NONE
    # Round the mesa's foot one sand alone, the dunes, so no rim cell blends more than four
    # layers.
    if f_reach(x - F_CENTRE[0], z - F_CENTRE[1]) < F_RADIUS + F_FOOT:
        return DUNES, NONE
    px += (fbm(x, z, 6, 211) - 0.5) * 140
    py += (fbm(x, z, 6, 213) - 0.5) * 140
    return (DUNES if within(F_DUNES, px, py) else FINE_SAND), NONE


# Spot F's tilt (D122's shape): the mesa top falls away towards its right and far rims,
# as the reference's does, F_TILT centimetres at most, from F_TILT_START metres before
# the mesa's middle to its rim along whichever of F_TILT_TOWARDS (the camera's right and
# its far side) a corner lies further along. A rim's top and foot share their corners, so the cliff keeps its height and the
# dunes at its foot dip with it, rising back to their level within F_TILT_FADE metres.
F_TILT, F_TILT_START, F_TILT_FADE = 600, 4.0, 16.0
F_TILT_TOWARDS = [(0.58, 0.82), F_FAR]


def f_tilt():
    """The shape offsets (cm, rows along x) of F_BOX's shape corners (every 2 cells, D187)."""
    rows = []
    for z in range(F_BOX[1], F_BOX[3] + 1, 2):
        row = []
        for x in range(F_BOX[0], F_BOX[2] + 1, 2):
            dx, dz = x - F_CENTRE[0], z - F_CENTRE[1]
            reach = f_reach(dx, dz)
            # How far towards the rim along the tilt's directions (the far one stretched as
            # the mesa is).
            along = max((dx * ax + dz * az) / (F_FAR_STRETCH if (ax, az) == F_FAR and dx * ax + dz * az > 0
                                               else 1.0) for ax, az in F_TILT_TOWARDS)
            t = min(1.0, max(0.0, (along + F_TILT_START) / (F_RADIUS + F_TILT_START)))
            fade = max(0.0, 1.0 - max(0.0, reach - F_RADIUS - 1) / F_TILT_FADE)
            row.append(-round(F_TILT * t * t * (3 - 2 * t) * fade))
        rows.append(row)
    return rows


# Spot F's ground details (D147): the two carved platforms, (piece, reference pixel x, y,
# yaw in degrees, metres across), and the flat stones' clusters, strokes in reference
# pixels on the mesa top: (points, radius in metres, density, seed).
F_PLATFORMS = [('platform-arc', 790, 830, 42, 27.0), ('platform-arc-worn', 840, 135, -107, 18.0)]
F_STONES = [([(400, 300), (470, 450)], 3.0, 0.45, 61), ([(440, 250), (520, 290)], 2.0, 0.4, 62),
            ([(920, 330), (1130, 400)], 3.0, 0.45, 63), ([(700, 600), (900, 640)], 2.5, 0.4, 64),
            ([(1020, 270), (1100, 300)], 2.0, 0.35, 65), ([(480, 470), (560, 560)], 2.0, 0.35, 66),
            ([(840, 340), (900, 360)], 1.5, 0.35, 67)]
# Smaller stones and pebbles strewn through the crust, thickest in its patch round the
# middle, sparse on the right, and trails of pebbles along its edges: (set, group, points, radius, density, size,
# seed). The stones and pebbles are the mesa's own (D150's `charred-mesa`), the flat stones
# Charred's.
F_STREWN = [('charred', 'Flat stones', [(450, 280), (650, 250), (900, 300)], 4.0, 0.35, 0.55, 71),
            ('charred', 'Flat stones', [(440, 400), (560, 450), (700, 420)], 3.0, 0.4, 0.55, 72),
            ('charred-mesa', 'Mesa pebbles', [(500, 300), (800, 280), (1000, 330)], 4.0, 0.3, 1.0, 73),
            ('charred-mesa', 'Mesa stones', [(680, 600), (900, 610)], 3.0, 0.3, 0.8, 74),
            ('charred-mesa', 'Mesa pebbles', [(380, 350), (450, 460), (620, 440), (820, 420), (1000, 450)],
             1.5, 0.3, 1.0, 75),
            ('charred-mesa', 'Mesa pebbles', [(1100, 360), (1100, 560), (1220, 720)], 1.5, 0.25, 1.0, 76),
            ('charred-mesa', 'Mesa stones', [(1250, 450), (1400, 600)], 3.0, 0.15, 0.8, 77)]


def cover(heights, water, span):
    """The ground and grass grids: the views' regions inside their frames, the rims' bands
    elsewhere, and the grass layer (its olive soil) under every cell grass grows on, so no
    bright sand shows between the blades; the dry swards of C, D and E keep their sand."""
    level, top, wet, dist = rims(heights, water, span)
    ground = paint(level, wet, dist, span)
    blades = grass(level, wet, dist, ground, span)
    sandy = bytearray(span * span)
    for cz in range(span):
        for cx in range(span):
            i = cz * span + cx
            if wet[i]:
                continue
            x, z = cx - HALO + 0.5, cz - HALO + 0.5
            # The renderer feathers grass a few cells past its painted cells, so the bare
            # sand of C, D and E is kept clear well outside their frames.
            for name, frame, soil_of in (('c', C, c_ground), ('d', D, d_ground), ('e', E, e_ground),
                                         ('a', A, None), ('b', B, b_ground), ('f', F, f_ground)):
                margin = 480 if name in 'cdef' else 160
                focus = VIEWS[name]['camera']
                px, py = frame.pixel(x, top[i], z)
                if name == 'f':
                    # F's ground covers its whole dune ground and a band round it, so its
                    # soils never meet the rims' bands of grass and dirt (a cell blends at
                    # most four layers).
                    if not (F_BOX[0] <= x < F_BOX[2] and F_BOX[1] <= z < F_BOX[3]):
                        # Round it, the rims' grass and dirt give way to plain sand.
                        if (F_BOX[0] - 6 <= x < F_BOX[2] + 6 and F_BOX[1] - 6 <= z < F_BOX[3] + 6
                                and ground[i] in (GRASS, RIM)):
                            ground[i], blades[i] = SAND, NONE
                        continue
                elif abs(x - focus[0]) > 60 or abs(z - focus[1]) > 60 or not (
                        -margin < px < frame.w + margin and -margin < py < frame.h + margin):
                    continue
                if name == 'a':
                    low = min(heights[(cz + dz) * (span + 1) + cx + dx] for dz in (0, 1) for dx in (0, 1))
                    soil, kind = a_ground(px, py, x, z, dist[i], low)
                else:
                    soil, kind = soil_of(px, py, x, z, dist[i], level[i])
                # The rim rock stays where it lies along a rim's bare edge in view B; the
                # other views' rims are clean sand (their rock is the walls', the masses'
                # and the plates').
                ground[i] = RIM if name == 'b' and soil == SAND and ground[i] == RIM else soil
                if level[i] >= MASS_LEVEL:
                    ground[i] = ROCK
                blades[i] = kind
                # The dry swards of C, D and E stand on bare sand.
                sandy[i] = soil == SAND
    # Nothing grows under a plate.
    for r in ROCKS:
        if r['piece'] not in ('slab-a', 'slab-b'):
            continue
        reach = 0.5 * PLATE[r['piece']] * r['scale']
        for cz in range(int(r['z'] - reach) + HALO, int(r['z'] + reach) + HALO + 1):
            for cx in range(int(r['x'] - reach) + HALO, int(r['x'] + reach) + HALO + 1):
                if math.hypot(cx - HALO + 0.5 - r['x'], cz - HALO + 0.5 - r['z']) < reach:
                    blades[cz * span + cx] = NONE
    ground = bytearray(GRASS if c and not dry_sand else g for g, c, dry_sand in zip(ground, blades, sandy))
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
    width, height, raw = grids.paint_from_cells(list(ground), span)
    grids.write(os.path.join(terrain, 'paint.grid'), 2, width, height, raw)
    print('grass on', sum(1 for v in blades if v), 'cells')


def author():
    import mcp
    c = mcp.Client()

    def blocks(op, **kw):
        if 'from_' in kw:
            kw['from'] = kw.pop('from_')
        return c.call('map_blocks', map=M, op=op, **kw)

    D = f'maps/test/{M}.utcm/map.json'
    new = True
    for attempt in range(60):  # a fresh server checks the package first
        try:
            c.call('create_map', id=M, name='Canyon Bench', size=SIZE, biome='wood-grave', folder='test')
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
        {'op': 'set', 'document': D, 'pointer': '/bases', 'value': []},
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
    columns = (SIZE + 2 * HALO) // 2 + 1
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
    for first, last, z in B_SHADE:
        blocks('level', level=B_SHADE_LEVEL, **box(first, last, z))
        blocks('paint', kind='rock', **box(first, last, z))
    for first, last, z in F_SHADE:
        blocks('level', level=F_SHADE_LEVEL, **box(first, last, z))
        blocks('paint', kind='rock', **box(first, last, z))
    for x, z, corner in [c for spot in SPOTS.values() for c in spot[2]] + A_MESA_CUTS:
        near = [x * 4 + (3.0 if 'e' in corner else 1.0), z * 4 + (3.0 if 's' in corner else 1.0)]
        blocks('cut', to=[x * 4 + 2.0, z * 4 + 2.0], corner=near)
    # F's mesa rounded: every convex corner of its outline cut at 45°.
    blocks('round', from_=[F_CENTRE[0] - F_RADIUS - 4, F_CENTRE[1] - F_RADIUS - 4],
           to=[F_CENTRE[0] + F_RADIUS + 4, F_CENTRE[1] + F_RADIUS + 4])
    # Its hills stood at the mesa's level while it was rounded, so no cut faces them; now
    # they drop to the dunes, uncut, for the Slope tool to join the two.
    for hill in 'hg':
        for a, b, z in runs('f', hill):
            blocks('unround', **box(a, b, z))
            blocks('level', level=1, **box(a, b, z))
    # The hills: A's shelf, C's court and E's flat rise to the plateau with no wall.
    for view in SPOTS:
        for hill in 'hg':
            if runs(view, hill):
                print(blocks('slope', points=outline(view, hill), fill=True))
    # E's shallows, cell by cell.
    blocks('cells', kind='shallow', points=E.line(3.0, E_STREAM), radius=E_STREAM_REACH)
    blocks('cells', kind='shallow', points=E.line(3.0, E_SPREAD), radius=E_SPREAD_REACH)

    S = f'maps/test/{M}.utcm/scenery.json'
    c.call('edit', label='The rock and the plants', commands=[
        {'op': 'set', 'document': S, 'pointer': '/objects', 'value': placed()},
    ])
    # The ground mounded up behind each mass.
    for stroke in mounds():
        c.call('map_shape', map=M, op='raise', points=stroke, radius=MOUND_REACH,
               falloff=MOUND_FALLOFF, amount=MOUND)
    c.call('map_shape', map=M, op='roughen', points=B_ROUGH_STROKE, radius=B_ROUGH_REACH,
           falloff=0.5, amount=B_ROUGH, seed=7)
    # F's mesa top tilted down towards its right and far rims.
    c.call('map_shape', map=M, op='set', **{'from': [F_BOX[0], F_BOX[1]]}, values=f_tilt())
    # F's ground details: what lies on its mesa taken away, then its platforms and stones
    # laid again (the other details are the Detail brush's and stay as they are).
    c.call('map_details', map=M, op='erase', radius=12,
           points=[[205, 58], [245, 58], [245, 70], [200, 70], [200, 80], [245, 80], [245, 90], [200, 90],
                   [200, 100], [240, 100], [240, 108], [205, 108]])
    c.call('map_details', map=M, op='place', set='charred-platforms', items=[
        {'piece': piece, 'x': round(F.at(px, py, 12.0)[0], 2), 'z': round(F.at(px, py, 12.0)[1], 2),
         'yaw': yaw, 'size': size} for piece, px, py, yaw, size in F_PLATFORMS])
    for points, radius, density, seed in F_STONES:
        c.call('map_details', map=M, op='scatter', set='charred', pick='Flat stones',
               points=F.line(12.0, points), radius=radius, density=density, seed=seed)
    for kit, pick, points, radius, density, size, seed in F_STREWN:
        c.call('map_details', map=M, op='scatter', set=kit, pick=pick, points=F.line(12.0, points),
               radius=radius, density=density, size=size, seed=seed)
    print(c.call('map_place', map=M, kind='start', x=38.5, z=222.5))
    print(c.call('map_place', map=M, kind='start', x=150.5, z=122.5))
    print(c.call('problems'))
    print(c.call('save', force=True))

    # The ground and the grass, painted from what the blocks made.
    heights, water, span = saved_grids()
    ground, blades = cover(heights, water, span)
    import grids
    width, height, raw = grids.paint_from_cells(list(ground), span)
    c.call('edit', label='Paint the ground', commands=[
        {'op': 'grid', 'document': f'maps/test/{M}.utcm/terrain/paint.grid', 'element': 'u8',
         'width': width, 'height': height, 'bytes': base64.b64encode(raw).decode()},
    ])
    c.call('edit', label='Paint grass', commands=[
        {'op': 'grid', 'document': f'maps/test/{M}.utcm/terrain/grass-cover.grid', 'element': 'u8',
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
