"""Authors Kit Bench, a local test map for automatic cliff kits (the Charred brief), through
the editor's MCP tools, in the Charred biome:

- **The Blob** (west): one raised level, roughly round and about 22 m across, its whole
  outline a chain of edge pieces (the acceptance view for placement and rotation jitter,
  after `best-edge-raised-plateau` in the references).
- **The Mesa** (east, level 2): straight runs and corners, with a ramp down its south side
  (two blocks long, as the editor makes them), lined by pieces falling with it.
- **The Slope** (south-east): the Mesa's south-east corner meets the plain over a slope
  (D128), so the cliff beside it falls along the slope's edge.

Run with your own server up (`CANOPY_MCP_PORT=<free port> ./target/release/canopy mcp
--data "$PWD"`, and the same port for this script): `python3 tools/maps/kit_bench.py`.
It creates the map (a local test map, not shipped), so remove the package first to rebuild
it. Shots: the Blob `--camera 30,34,0.22,0 --pitch 55`, the ramp `--camera 72,52,0.2,0
--pitch 45`, the slope edge `--camera 96,48,0.2,0 --pitch 45`."""
import math, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'kit-bench'
SIZE = 128
BORDER = 8
c = mcp.Client()

for attempt in range(60):  # a fresh server checks the package first
    try:
        c.call('create_map', id=M, name='Kit Bench', size=SIZE, biome='charred', folder='showcase')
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


def circle(cx, cz, r, n=28):
    return [[cx + r * math.cos(a), cz + r * math.sin(a)] for a in (k * 2 * math.pi / n for k in range(n))]


# The Blob: a round raised level, its turning corners cut at 45°.
c.call('map_blocks', map=M, op='level', points=circle(30, 30, 11), fill=True, level=2)
c.call('map_blocks', map=M, op='round', **{'from': [12, 12]}, to=[48, 48])

# The Mesa and its ramp down the south side.
c.call('map_blocks', map=M, op='level', **{'from': [56, 16]}, to=[103.9, 43.9], level=2)
c.call('map_blocks', map=M, op='ramp', **{'from': [72, 42]}, to=[72, 50], radius=1, level=2)

# The Slope at the Mesa's south-east.
print(c.call('map_blocks', map=M, op='slope', points=[[92, 44], [102, 44]], radius=2, mode='rise'))

print(c.call('problems'))
print(c.call('save', force=True))
