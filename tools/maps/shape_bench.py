"""Authors Shape Bench, the showcase of sculpted ground within block levels (D122), through
the editor's MCP tools (`map_blocks` for the levels, `map_shape` for the sculpt), in the
wood-grave biome:

- **The Hill** (north-west): a round hill about six metres over the plain, smoothed.
- **The Hollow** (south-west): a bowl sunk about five metres into the plain.
- **The Long Slope** (north-east): a level-2 plateau whose floor falls 4.5 m from west to
  east; its south cliff keeps its lip all along, falling with the floor, and the ground at
  its foot follows. A ramp climbs onto it from the west, and an ant house stands on its
  gentle slope.
- **The Pond** (south): shallow water round a deep heart, its banks raised into low hills;
  the shore stays at its level.

Run with your own server up (`CANOPY_MCP_PORT=<free port> ./target/release/canopy mcp
--data "$PWD"`, and the same port for this script): `python3 tools/maps/shape_bench.py`.
It creates the map, so remove the package first to rebuild it."""
import math, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'shape-bench'
SIZE = 192
BORDER = 12
HALO = 16
c = mcp.Client()


def blocks(op, points, **kw):
    c.call('map_blocks', map=M, op=op, points=points, fill=True, **kw)


def shape(op, points, **kw):
    return c.call('map_shape', map=M, op=op, points=points, **kw)


def circle(cx, cz, r, n=28, squash=1.0, wobble=0.0, seed=0):
    return [[cx + r * (1 + wobble * math.sin(3 * a + seed)) * math.cos(a),
             cz + r * squash * (1 + wobble * math.sin(3 * a + seed)) * math.sin(a)]
            for a in (k * 2 * math.pi / n for k in range(n))]


for attempt in range(60):  # a fresh server checks the package first
    try:
        c.call('create_map', id=M, name='Shape Bench', size=SIZE, biome='wood-grave', folder='showcase')
        break
    except RuntimeError as error:
        if 'check' not in str(error):
            raise
        time.sleep(2)
D = f'maps/showcase/{M}.utcm/map.json'
c.call('edit', label='No starts yet; the playable area; afternoon', commands=[
    {'op': 'set', 'document': D, 'pointer': '/playerStarts', 'value': []},
    {'op': 'set', 'document': D, 'pointer': '/entities', 'value': []},
    {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
    {'op': 'set', 'document': D, 'pointer': '/playable',
     'value': {'x': BORDER, 'z': BORDER, 'width': SIZE - 2 * BORDER, 'height': SIZE - 2 * BORDER}},
    {'op': 'set', 'document': D, 'pointer': '/landscape',
     'value': {'environment': {'hour': 15.0, 'playing': False}}},
])
c.call('map_blocks', map=M, op='flat')

# Forest floor round the playable area.
c.call('map_blocks', map=M, op='paint', **{'from': [-15.9, -15.9]}, to=[SIZE + 15.9, SIZE + 15.9], kind='wall')
c.call('map_blocks', map=M, op='paint', **{'from': [BORDER + 4, BORDER + 4]},
       to=[SIZE - BORDER - 4.1, SIZE - BORDER - 4.1], kind='ground')

# --- The plateau of the Long Slope (level 2) and its ramp from the west.
c.call('map_blocks', map=M, op='level', **{'from': [100, 20]}, to=[175.9, 87.9], level=2)
# One ramp (D140) four blocks wide with its corners left out, as the map was first made:
# its middle two blocks six long, a lane of four either side.
for at, width, length in (([100, 52], 2, 6), ([100, 58], 1, 4), ([100, 46], 1, 4)):
    c.call('map_blocks', map=M, op='ramp', at=at, direction='w', width=width, length=length)

# --- The Pond: shallow water round a deep heart.
blocks('paint', circle(108, 148, 18, 28, wobble=0.12, seed=2), kind='shallow')
blocks('paint', circle(108, 148, 9, 20, wobble=0.1, seed=5), kind='deep')
c.call('map_blocks', map=M, op='round', **{'from': [-15.9, -15.9]}, to=[SIZE + 15.9, SIZE + 15.9])

print(c.call('map_place', map=M, kind='start', x=36.5, z=96.5))
print(c.call('map_place', map=M, kind='start', x=160.5, z=148.5))

# --- The sculpt.
# The Hill: a dab, then smoothed.
shape('raise', [[56, 48]], radius=4.5, amount=600, falloff=1.0)
shape('smooth', [[56, 48]], radius=5.5, strength=0.5)
# The Hollow.
shape('lower', [[52, 148]], radius=4.5, amount=500, falloff=0.9)
shape('smooth', [[52, 148]], radius=6, strength=0.6)

# The Long Slope, set corner by corner: the plateau's floor falls 4.5 m from x 104 to 172;
# past its south cliff (z 88) the ground at the foot eases back to its level over three
# blocks, so the cliff keeps its 3 m all along.
n = (SIZE + 2 * HALO) // 4 + 1
x0, z0 = 104, 16
rows = []
for j in range((z0 + HALO) // 4, (100 + HALO) // 4 + 1):
    z = j * 4 - HALO
    row = []
    for i in range((x0 + HALO) // 4, (176 + HALO) // 4 + 1):
        x = i * 4 - HALO
        fall = min(max(x - 104, 0), 68) / 68.0
        fade = 1.0 if z <= 88 else max(0.0, 1.0 - (z - 88) / 12.0)
        row.append(-round(450 * fall * fade))
    rows.append(row)
print(c.call('map_shape', map=M, op='set', **{'from': [x0, z0]}, values=rows))

# The Pond's banks: low hills round it (the shore keeps its level).
shape('raise', circle(108, 148, 27, 32), radius=2.5, amount=180, falloff=0.8)
shape('roughen', circle(108, 148, 30, 32), radius=3, amount=60, seed=7)

# An ant house on the Long Slope's gentle floor (about 50 cm across its footprint).
c.call('edit', label='An ant house on the slope', commands=[
    {'op': 'insert', 'document': D, 'pointer': '/entities', 'index': 0, 'value': {
        'id': 'bench.house', 'definition': 'building.ants.house', 'owner': 'player.1',
        'initialState': {'construction': 'complete'},
        'position': {'x': 135.5, 'y': 55.5}, 'rotation': 0.0}},
])

print(c.call('map_info', map=M))
print(c.call('problems'))
print(c.call('save', force=True))
