"""Authors Kit Bench, the test map of automatic cliff kits (the Charred brief), through the
editor's MCP tools, in the `kit-bench` biome (the forest floor with the placeholder kit):

- **The Mesa** (north-west, level 2): straight runs and outer corners, a notch on its north
  side (inner corners), a ramp down its east side; its west half rises a level more
  (level 3), so a two-level wall meets one-level walls in T-junctions.
- **The Rounded Mesa** (north-east, level 2): its corners cut at 45° (diagonals), and a
  pond at its south foot (a wall straight into water).
- **The Canyon** (south): two level-3 plateaus facing each other across a channel of
  water, open to the plain at its east end (a cliff meeting ground and water).

Run with your own server up (`CANOPY_MCP_PORT=<free port> ./target/release/canopy mcp
--data "$PWD"`, and the same port for this script): `python3 tools/maps/kit_bench.py`.
It creates the map (a local test map, not shipped: its starts are not playable), so remove
the package first to rebuild it."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'kit-bench'
SIZE = 128
BORDER = 8
c = mcp.Client()

for attempt in range(60):  # a fresh server checks the package first
    try:
        c.call('create_map', id=M, name='Kit Bench', size=SIZE, biome='kit-bench', folder='showcase')
        break
    except RuntimeError as error:
        if 'check' not in str(error):
            raise
        time.sleep(2)
D = f'maps/showcase/{M}.utcm/map.json'
c.call('edit', label='No units; the playable area; afternoon', commands=[
    {'op': 'set', 'document': D, 'pointer': '/playerStarts', 'value': []},
    {'op': 'set', 'document': D, 'pointer': '/entities', 'value': []},
    {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
    {'op': 'set', 'document': D, 'pointer': '/playable',
     'value': {'x': BORDER, 'z': BORDER, 'width': SIZE - 2 * BORDER, 'height': SIZE - 2 * BORDER}},
    {'op': 'set', 'document': D, 'pointer': '/landscape',
     'value': {'environment': {'hour': 15.0, 'playing': False}}},
])
c.call('map_blocks', map=M, op='flat')


def box(x0, z0, x1, z1, level):
    c.call('map_blocks', map=M, op='level', **{'from': [x0, z0]}, to=[x1 - 0.1, z1 - 0.1], level=level)


def paint(x0, z0, x1, z1, kind):
    c.call('map_blocks', map=M, op='paint', **{'from': [x0, z0]}, to=[x1 - 0.1, z1 - 0.1], kind=kind)


# The Mesa, its notch, its high west half and its ramp.
box(16, 16, 60, 52, 2)
box(32, 16, 40, 24, 1)
box(16, 32, 36, 52, 3)
c.call('map_blocks', map=M, op='ramp', **{'from': [58, 42]}, to=[63, 42], radius=1, level=2)

# The Rounded Mesa and the pond at its foot.
box(72, 16, 108, 48, 2)
c.call('map_blocks', map=M, op='round', **{'from': [70, 14]}, to=[110, 50])
paint(76, 48, 104, 56, 'shallow')
paint(84, 48, 96, 52, 'deep')

# The Canyon: two high plateaus across a channel open to the plain at its east end.
box(16, 64, 64, 80, 3)
box(16, 88, 64, 108, 3)
paint(16, 80, 72, 88, 'shallow')
paint(16, 82, 56, 86, 'deep')

print(c.call('map_place', map=M, kind='start', x=100.5, z=72.5))
print(c.call('map_place', map=M, kind='start', x=100.5, z=100.5))
print(c.call('map_info', map=M))
print(c.call('problems'))
print(c.call('save', force=True))
