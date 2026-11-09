"""Authors Kit Bench, a local test map for automatic cliff kits (the Charred brief), through
the editor's MCP tools, in the Charred biome:

- **The Plateau** (west): one raised level, four blocks square with its corners cut, so
  its rim is an octagon about 18 m across that the kit rounds (the acceptance view for
  placement, after `best-edge-raised-plateau` in the references): grass in its middle,
  sand out to the plates.
- **The Mesa** (east, level 2): straight runs and corners, with a ramp down its south side
  (two blocks long, as the editor makes them), lined by pieces falling with it.
- **The Slope** (south-east): the Mesa's south-east corner meets the plain over a slope
  (D128), so the cliff beside it dies into the hill.

Run with your own server up (`CANOPY_MCP_PORT=<free port> ./target/release/canopy mcp
--data "$PWD"`, and the same port for this script): `python3 tools/maps/kit_bench.py`.
It creates the map (a local test map, not shipped), so remove the package first to rebuild
it. Shots: the Plateau `--camera 28,31,0.15,0 --pitch 55` and from above `--camera
28,28,0.2,0 --pitch 89`, the ramp `--camera 74,52,0.2,0 --pitch 45` (its sides with yaw
90 and -90 from `74,46`), the slope edge `--camera 96,48,0.2,0 --pitch 45`."""
import base64, math, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'kit-bench'
SIZE = 128
BORDER = 8
HALO = 16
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

# The Plateau: four blocks square, one level up, its corner blocks cut at 45°.
PLATEAU = (28.0, 28.0)
c.call('map_blocks', map=M, op='level', **{'from': [20, 20]}, to=[35.9, 35.9], level=2)
c.call('map_blocks', map=M, op='round', **{'from': [16, 16]}, to=[40, 40])

# The Mesa and its ramp down the south side.
c.call('map_blocks', map=M, op='level', **{'from': [56, 16]}, to=[103.9, 43.9], level=2)
c.call('map_blocks', map=M, op='ramp', **{'from': [74, 42]}, to=[74, 50], radius=1, level=2)

# The Slope at the Mesa's south-east.
print(c.call('map_blocks', map=M, op='slope', points=[[92, 44], [102, 44]], radius=2, mode='rise'))

# The Plateau's ground: a grass patch in its middle (the biome's ground layer 1, rim grass
# inside short grass), its outline wandering; sand (the base) everywhere else.
span = SIZE + 2 * HALO
ground = bytearray(span * span)
cover = bytearray(span * span)
for cz in range(span):
    for cx in range(span):
        x, z = cx - HALO + 0.5 - PLATEAU[0], cz - HALO + 0.5 - PLATEAU[1]
        r, a = math.hypot(x, z), math.atan2(z, x)
        edge = 4.3 + 0.7 * math.sin(3 * a + 0.6) + 0.4 * math.sin(7 * a + 2.1)
        if r < edge:
            ground[cz * span + cx] = 1
            cover[cz * span + cx] = 1 if r < edge - 1.6 else 2
for name, grid in (('ground', ground), ('grass-cover', cover)):
    c.call('edit', label=f'Paint the {name}', commands=[
        {'op': 'grid', 'document': f'maps/showcase/{M}.utcm/terrain/{name}.grid', 'element': 'u8',
         'width': span, 'height': span, 'bytes': base64.b64encode(bytes(grid)).decode()},
    ])

print(c.call('problems'))
print(c.call('save', force=True))
