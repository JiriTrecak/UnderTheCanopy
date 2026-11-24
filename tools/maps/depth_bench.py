"""Authors Depth Bench, the showcase of sixteen cliff levels and voids (D118, "Depth"),
through the editor's MCP tools, in the enchanted-forest biome:

- **The Spire** (north-west): terraces stepping up from the plain (level 1) to level 15,
  45 m over it, each one level-five step a 15 m cliff, with a ramp up the first.
- **The Chasm** (across the middle): a void winding from west to east between the plain
  and a shelf at level 2; a narrow land bridge crosses it, a ramp at its south end.
- **The Pit** (south-east): a round void sunk into a level-10 plateau, its ledge 30 m
  over the plain, with a ramp stair up to it.

Run with your own server up (`CANOPY_MCP_PORT=<free port> ./target/release/canopy mcp
--data "$PWD"`, and the same port for this script): `python3 tools/maps/depth_bench.py`.
It creates the map, so remove the package first to rebuild it."""
import math, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'test-editor'
SIZE = 192
BORDER = 12
c = mcp.Client()


def blocks(op, points, **kw):
    c.call('map_blocks', map=M, op=op, points=points, fill=True, **kw)


def ramp(at, direction, width, length):
    """A ramp stamped across a cliff (D140): centred on `at`, falling `direction`, `width`
    blocks across and `length` along its fall."""
    c.call('map_blocks', map=M, op='ramp', at=at, direction=direction, width=width, length=length)


def circle(cx, cz, r, n=28, squash=1.0, wobble=0.0, seed=0):
    return [[cx + r * (1 + wobble * math.sin(3 * a + seed)) * math.cos(a),
             cz + r * squash * (1 + wobble * math.sin(3 * a + seed)) * math.sin(a)]
            for a in (k * 2 * math.pi / n for k in range(n))]


for attempt in range(60):  # a fresh server checks the package first
    try:
        c.call('create_map', id=M, name='Depth Bench', size=SIZE, biome='enchanted-forest', folder='test')
        break
    except RuntimeError as error:
        if 'check' not in str(error):
            raise
        time.sleep(2)
D = f'maps/test/{M}.utcm/map.json'
c.call('edit', label='No starts yet; the playable area; evening', commands=[
    {'op': 'set', 'document': D, 'pointer': '/playerStarts', 'value': []},
    {'op': 'set', 'document': D, 'pointer': '/bases', 'value': []},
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

# --- The Spire: terraces at levels 5, 10 and 15 in the north-west.
blocks('level', [[20, 20], [92, 20], [92, 64], [20, 64]], level=5)
blocks('level', [[20, 20], [72, 20], [72, 48], [20, 48]], level=10)
blocks('level', [[20, 20], [52, 20], [52, 36], [20, 36]], level=15)

# --- The Chasm: a void across the middle, the plain (level 1) to its north, a shelf at
# level 2 to its south; a land bridge of plain ground over it.
blocks('level', [[20, 112], [172, 112], [172, 172], [20, 172]], level=2)
CHASM = [[16, 84], [60, 80], [100, 88], [140, 80], [176, 86], [176, 108], [140, 104],
         [100, 112], [60, 104], [16, 108]]
blocks('paint', CHASM, kind='void')
c.call('map_blocks', map=M, op='paint', **{'from': [92, 80]}, to=[103.9, 116], kind='ground')
c.call('map_blocks', map=M, op='level', **{'from': [92, 80]}, to=[103.9, 111.9], level=1)
ramp([98, 112], 'n', 3, 4)

# --- The Pit: a void in a level-10 plateau.
blocks('level', [[120, 124], [172, 124], [172, 172], [120, 172]], level=10)
blocks('paint', circle(148, 150, 14, 24, wobble=0.1, seed=4), kind='void')

c.call('map_blocks', map=M, op='round', **{'from': [-15.9, -15.9]}, to=[SIZE + 15.9, SIZE + 15.9])

print(c.call('map_place', map=M, kind='start', x=128.5, z=48.5))
print(c.call('map_place', map=M, kind='start', x=60.5, z=152.5))
print(c.call('problems'))
print(c.call('save', force=True))
