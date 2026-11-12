"""Authors Slope Bench, the bench of slopes (D128): natural hills joining two block levels with
no wall, through the editor's MCP tools, in the wood-grave biome:

- a level-2 plateau across the north, a level-1 bank to the south-west and a canyon of deep
  water (level 0) down the east, under both;
- **the hill**: the bank rises into the plateau along the middle of its edge (a slope
  stroke, `rise`), so the bank's start reaches the plateau's on foot only over it;
- **the meeting**: further west a shorter stretch of the edge where both sides give way
  (`meet`).

The canyon's walls and the rest of the plateau's edge stay cliffs.

    CANOPY_MCP_PORT=<free port> just mcp      # a headless editor (or ./target/release/canopy mcp --data "$PWD")
    CANOPY_MCP_PORT=<port> python3 tools/maps/slope_bench.py

It creates the map, so remove `base/maps/showcase/slope-bench.utcm` first to rebuild it. The
capture group `slope` (`canopy capture-screens --only slope`) shoots its edge before and
after, and the pathing view across the hill."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'slope-bench'
SIZE = 128
BORDER = 12
HALO = 16
EDGE = 60  # the plateau's south edge (world z), on a block line
c = mcp.Client()

for attempt in range(60):  # a fresh server checks the package first
    try:
        c.call('create_map', id=M, name='Slope Bench', size=SIZE, biome='wood-grave', folder='showcase')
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

# The plateau (level 2) across the north, the canyon (deep water at level 0) down the east.
c.call('map_blocks', map=M, op='level', **{'from': [-15.9, -15.9]}, to=[SIZE + 15.9, EDGE - 0.1], level=2)
c.call('map_blocks', map=M, op='level', **{'from': [88, -15.9]}, to=[103.9, SIZE + 15.9], level=0)
c.call('map_blocks', map=M, op='paint', **{'from': [88, -15.9]}, to=[103.9, SIZE + 15.9], kind='deep')

# The starts (each levels a pad round it): one on the plateau, one on the bank.
print(c.call('map_place', map=M, kind='start', x=40.5, z=34.5))
print(c.call('map_place', map=M, kind='start', x=44.5, z=88.5))

# The hill: the bank rises into the plateau along the middle of its edge.
print(c.call('map_blocks', map=M, op='slope', points=[[36, EDGE], [52, EDGE], [72, EDGE]],
             radius=1, mode='rise'))
# The meeting: both sides give way, further west.
print(c.call('map_blocks', map=M, op='slope', points=[[14, EDGE], [24, EDGE]],
             radius=0, mode='meet'))

print(c.call('map_info', map=M))
print(c.call('problems'))
print(c.call('save', force=True))
