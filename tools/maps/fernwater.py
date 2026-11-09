"""Blocks out Fernwater, a 1v1 sketch of Jiri's river valley (2026-11-09): each player's hill
fills the back of the map, the main its higher half and the natural its lower half beside
it, one ramp between them and one down to the ground; everything in front is open ground
round a river in the middle, crossed at fords. Big trees, chunky stones and a mushroom
stand in it (placeholders in blocks for now: closed forest for trunks, rock for stones, a
small raised island for the mushroom's cap). Ferns along the river come later (brush is
not a rule yet).

Only what a person does with the block editor, through the editor's MCP tools, with point
symmetry on: everything is drawn in the north half and mirrored into the south.

    CANOPY_MCP_PORT=7440 just mcp            # in one shell
    CANOPY_MCP_PORT=7440 python3 tools/maps/fernwater.py

It creates the map, so remove the package first to rebuild it.

North (z = 0) is up. Levels: 3 the main, 2 the natural (and the mushroom's cap), 1 the
ground and the river (water sinks into its blocks)."""
import math, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'fernwater'
SIZE = 256
C = SIZE / 2
D = f'maps/skirmish/{M}.utcm/map.json'
c = mcp.Client()


def blocks(op, points, **kw):
    """`op` over the blocks inside the outline `points` (world cells)."""
    c.call('map_blocks', map=M, op=op, points=points, fill=True, **kw)


def fill(kind, points):
    """Paints the cells inside the outline `points` a kind (soft, cell-exact edges)."""
    c.call('map_blocks', map=M, op='fill', points=points, kind=kind)


def stroke(kind, points, radius):
    """Paints cells a kind along a line, `radius` cells either side."""
    c.call('map_blocks', map=M, op='cells', points=points, radius=radius, kind=kind)


def box(op, a, b, **kw):
    c.call('map_blocks', map=M, op=op, **{'from': list(a)}, to=list(b), **kw)


def ramp(top, foot, level, radius=1.4):
    c.call('map_blocks', map=M, op='ramp', **{'from': list(top)}, to=list(foot), radius=radius, level=level)


def ring(cx, cz, r, n=20, squash=1.0, wobble=0.1, seed=0.0):
    return [[cx + r * (1 + wobble * math.sin(3 * a + seed)) * math.cos(a),
             cz + r * squash * (1 + wobble * math.sin(3 * a + seed)) * math.sin(a)]
            for a in (k * 2 * math.pi / n for k in range(n))]


def mirror(p):
    return [SIZE - p[0], SIZE - p[1]]


# ------------------------------------------------------------------------ the map
for attempt in range(60):  # a fresh server checks the package first
    try:
        c.call('create_map', id=M, name='Fernwater', size=SIZE, biome='underleaf', folder='skirmish')
        break
    except RuntimeError as error:
        if 'check' not in str(error):
            raise
        time.sleep(2)
c.call('edit', label='Fernwater: a blank valley', commands=[
    {'op': 'set', 'document': D, 'pointer': '/playerStarts', 'value': []},
    {'op': 'set', 'document': D, 'pointer': '/entities', 'value': []},
    {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
    {'op': 'set', 'document': f'maps/skirmish/{M}.utcm/package.json', 'pointer': '/description',
     'value': 'Two hills, one river. Hold the fords.'},
])
c.call('map_blocks', map=M, op='flat', symmetry='point')

# Forest everywhere, then the playable valley (the north half; the south is its mirror).
box('paint', (-15.9, -15.9), (SIZE + 15.9, SIZE + 15.9), kind='wall')
VALLEY = [[C, C + 2], [6, 134], [8, 96], [12, 52], [24, 18], [56, 7], [100, 5], [150, 6],
          [196, 8], [230, 16], [248, 44], [250, 96], [250, 124], [C, C - 2]]
blocks('paint', VALLEY, kind='ground')
fill('ground', VALLEY)

# ------------------------------------------------------------------------ the hill
# One hill in the back of the map, in two halves (Jiri: "main is half the hill, natural is
# the other half, then ramp going bottom"): the main the higher half (level 3) in the
# west, the natural the lower half (level 2) in the east, one ramp between them and one
# down to the ground (level 1). Everything in front of the hill is open ground.
HILL_FRONT = [[8, 78], [40, 84], [90, 80], [128, 76], [170, 80], [214, 84], [248, 76]]
NATURAL = [[8, 6], [250, 6]] + list(reversed(HILL_FRONT))
blocks('level', NATURAL, level=2)
MAIN = [[8, 6], [118, 6], [122, 30], [116, 56], [120, 80], [90, 80], [40, 84], [8, 78]]
blocks('level', MAIN, level=3)

# Round the plateaus' corners so the hill reads as a hill, not a stack of boxes.
box('round', (-15.9, -15.9), (SIZE + 15.9, SIZE + 15.9))

# The main ramp east down to the natural; the natural's ramp down to the ground.
ramp((116, 42), (132, 44), level=3, radius=1.8)
ramp((188, 78), (190, 94), level=2, radius=2.0)

# ------------------------------------------------------------------------ the landmarks
# A giant trunk at the back of the main (closed forest), another at the natural's back.
fill('wall', ring(16, 18, 14, wobble=0.08, seed=0.4))
fill('wall', ring(236, 18, 10, wobble=0.1, seed=2.0))
# Chunky stones in the open ground, splitting its lanes.
blocks('paint', ring(150, 104, 4, n=12, wobble=0.2), kind='rock')
blocks('paint', ring(212, 110, 4, n=12, wobble=0.2), kind='rock')
# The mushroom: a cap above the open ground (the watchtower's place), climbed from the
# north.
CAP = ring(96, 106, 6, n=16, wobble=0.05)
blocks('level', CAP, level=2)
ramp((96, 100), (96, 92), level=2, radius=1.0)

# ------------------------------------------------------------------------ the river
# Deep water winding through the lowland (half drawn, half mirrored), and three fords:
# a wide one in each side's west and a narrow one in the middle.
RIVER = [[-16, 120], [18, 116], [48, 124], [78, 134], [106, 132], [C, C]]
stroke('deep', RIVER, 9)
stroke('shallow', [[58, 114], [68, 142]], 7)     # the wide ford (and its mirror)
stroke('shallow', [[C - 2, C - 12], [C + 2, C + 12]], 3.5)  # the middle ford

# ------------------------------------------------------------------------ bases and camps
for p in ([62.5, 32.5], mirror([62.5, 32.5])):
    print(c.call('map_place', map=M, kind='start', x=p[0], z=p[1]))
SITES = [
    (182, 34),   # the natural, the hill's lower half
    (232, 100),  # a third at the hill's foot, east
    (40, 102),   # a fourth at the hill's foot, west
    (170, 98),   # a fifth in the open, by the middle ford
]
for (x, z) in SITES:
    for p in ([x, z], mirror([x, z])):
        print(c.call('map_place', map=M, kind='amber', x=p[0], z=p[1]))
for (p, tier) in [((68, 98), 'easy'), ((124, 108), 'medium')]:
    for q in (list(p), mirror(list(p))):
        print(c.call('map_place', map=M, kind='camp', x=q[0], z=q[1], tier=tier))
print(c.call('problems'))
print(c.call('save'))
