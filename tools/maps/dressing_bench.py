"""Authors Dressing Bench, a local test map (not shipped) for Wood Grave's dressing pieces
(D161, `base/scenery/wood-grave/`), in the wood-grave biome, through the editor's MCP tools:

- **The Rise** (north-west): a one-level plateau with the overgrown stump on it, clover, ivy and
  moss on its top and lip, ferns and flowers at its foot.
- **The Channel** (middle): a narrow strip of deep water with the long log lying across it,
  reeds on its banks, the short log and the branch beside it.
- **The Grove** (east): the giant mushrooms, the large and medium ones, a cluster and saplings.
- A player start (south-west) for a main hall beside them, for scale.

Run with your own server up (`CANOPY_MCP_PORT=<free port> ./target/release/canopy mcp --data
"$PWD"`, and the same port for this script): `python3 tools/maps/dressing_bench.py`. It creates
the map, so remove its package first to rebuild it. Shots: the whole bench `--camera 48,52,0.8,0`,
the Rise `--camera 27,34,0.4,0`, the Channel `--camera 58,34,0.35,0`, the Grove `--camera
72,60,0.45,0`; add `--pitch 89` to look from straight above."""
import math, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp

M = 'dressing-bench'
SIZE = 128
BORDER = 8
c = mcp.Client()

for attempt in range(60):  # a fresh server checks the package first
    try:
        c.call('create_map', id=M, name='Dressing Bench', size=SIZE, biome='wood-grave', folder='showcase')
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
c.call('map_blocks', map=M, op='level', **{'from': [12, 12]}, to=[39.9, 39.9], level=2)
c.call('map_blocks', map=M, op='paint', kind='deep', **{'from': [56, 8]}, to=[59.9, 119.9])

# (piece, x, z, yaw in degrees, scale, absolute height or None to stand on the terrain). The
# log across the channel lies at the banks' height (level 1, 3 m), not on the channel's bed.
GROUND = 3.0
P = [
    ('stump', 25, 24, 20, 1.0, None),
    ('clover-round', 34, 16, 0, 1.0, None), ('clover-wide', 15, 33, 40, 1.0, None),
    ('clover-small', 36, 30, 110, 1.0, None), ('clover-spread', 20, 36, 200, 1.0, None),
    ('ivy-creeper', 33, 37, 30, 1.0, None), ('ivy-mat', 14, 17, 0, 1.0, None), ('ivy-heap', 37, 23, 0, 1.0, None),
    ('moss-patch', 29, 34, 90, 1.0, None), ('moss-cushion', 16, 25, 0, 1.0, None), ('moss-tuft', 31, 15, 0, 1.0, None),
    ('fern-crown', 42, 30, 0, 1.0, None), ('fern-fronds', 30, 42, 180, 1.0, None),
    ('fern-upright', 42, 20, 60, 1.0, None), ('flowers', 22, 42, 0, 1.0, None),
    ('flowers-small', 25, 43, 0, 1.0, None), ('clover-wide', 38, 43, 70, 1.0, None),
    ('log', 58, 30, 8, 1.0, GROUND), ('reeds-tall', 54, 22, 0, 1.0, None), ('reeds-low', 61.5, 40, 0, 1.0, None),
    ('reeds-tall', 62, 18, 90, 0.9, None), ('log-short', 48, 46, 70, 1.0, None), ('branch', 66, 46, 160, 1.0, None),
    ('moss-cushion', 52, 30, 0, 0.8, None), ('ivy-heap', 64, 28, 0, 1.0, None),
    ('mushroom-giant', 76, 56, 0, 1.0, None), ('mushroom-giant-twin', 84, 68, 200, 1.0, None),
    ('mushroom-large-dome', 70, 66, 0, 1.0, None), ('mushroom-large-flat', 80, 46, 90, 1.0, None),
    ('mushroom-round', 68, 54, 0, 1.0, None), ('mushroom-cone', 71, 50, 0, 1.0, None),
    ('mushroom-cap', 66, 60, 0, 1.0, None), ('mushroom-cluster', 73, 72, 0, 1.0, None),
    ('sapling', 64, 72, 0, 1.0, None), ('sapling-forked', 84, 80, 0, 1.0, None),
    ('clover-round', 68, 76, 0, 1.0, None), ('moss-patch', 78, 74, 30, 1.0, None),
    ('fern-crown', 86, 56, 0, 1.0, None), ('flowers', 74, 64, 0, 1.0, None),
]
objects = [{'id': f'dress.{i}', 'asset': f'scenery.wood-grave-{p}', 'x': x, 'z': z,
            'elevation': h or 0.0, 'heightMode': 'absolute' if h else 'terrain',
            'yaw': round(math.radians(y), 4), 'scale': s}
           for i, (p, x, z, y, s, h) in enumerate(P)]
c.call('edit', label='The dressing pieces', commands=[
    {'op': 'set', 'document': f'maps/showcase/{M}.utcm/scenery.json', 'pointer': '/objects', 'value': objects}])
print(c.call('map_place', map=M, kind='start', x=26, z=72))
print(c.call('save', force=True))
print(len(objects), 'pieces placed')
