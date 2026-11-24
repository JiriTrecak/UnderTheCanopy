"""Authors Patch Bench (D169), the showcase of the Patch tool, through the editor's MCP
tools: a few plateaus, low ground with a pond and a forest-floor frame, dressed with
patches of the `patch.forest-grove` recipe (and one of `patch.leaf-litter`), so the
recipe's gradient shows on varied ground:

- **the west plateau** (level 2): one large grove painted in strokes, its core reached;
- **the east plateau** (level 2): leaf litter along its rim;
- **the low ground** (level 1): small groves that never reach their core, one beside the
  pond (its pieces keep off the water);
- **the frame** (forest floor, south): the same outline three times at densities 0.5, 1
  and 1.8.

Every patch is one object the editor selects, edits and deletes (`map_patch`).

    CANOPY_MCP_PORT=<free port> just mcp      # a headless editor
    CANOPY_MCP_PORT=<port> python3 tools/maps/patch_bench.py

builds the map, or rebuilds it in place when it exists.

    python3 tools/maps/patch_bench.py shot <name> [--out <png>]   # one of VIEWS"""
import os, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
M = 'test-patches'
SIZE = 320
BORDER = 16

WEST = ((24, 24), (136, 124))
EAST = ((188, 28), (300, 112))
FRAME_Z = 224
POND = ((228, 148), (276, 196))
STARTS = [(49.5, 177.5), (153.5, 141.5)]  # on the building lattice (1.5 + 4k)

# The patches: (recipe, density, seed, strokes [(points, radius)]).
PATCHES = [
    ('patch.forest-grove', 1.0, 1, [([(46, 52), (80, 46), (112, 62), (114, 92)], 26),
                                    ([(60, 96), (86, 100)], 18)]),
    ('patch.leaf-litter', 1.0, 2, [([(210, 62), (240, 56), (274, 66)], 18)]),
    ('patch.forest-grove', 1.0, 3, [([(92, 156), (104, 166)], 15)]),
    ('patch.forest-grove', 1.0, 4, [([(206, 162), (212, 182)], 13)]),
    ('patch.forest-grove', 1.0, 5, [([(150, 198), (166, 198)], 12)]),
]
# The same outline three times on the frame, at three densities.
DENSITIES = [(56, 0.5), (160, 1.0), (264, 1.8)]
FRAME_BLOB = [((-18, -8), (14, -12), (20, 10)), 26]

# Shots: focus x, z, zoom, then pitch and hour (the game's camera at zoom 1 frames about
# 128 m across).
VIEWS = {
    'grove': ((80, 72, 1.0), 56, 12),
    'grove-close': ((84, 70, 0.55), 56, 12),
    'compare': ((90, 70, 0.75), 70, 12),
    'litter': ((244, 60, 1.0), 56, 12),
    'low': ((150, 170, 1.0), 56, 12),
    'density-0.5': ((56, 270, 0.9), 56, 12),
    'density-1': ((160, 270, 0.9), 56, 12),
    'density-1.8': ((264, 270, 0.9), 56, 12),
    'overview': ((160, 160, 2.6), 60, 12),
}


def author():
    import mcp
    c = mcp.Client()

    def blocks(op, **kw):
        if 'from_' in kw:
            kw['from'] = kw.pop('from_')
        return c.call('map_blocks', map=M, op=op, **kw)

    D = f'maps/test/{M}.utcm/map.json'
    for attempt in range(60):  # a fresh server checks the package first
        try:
            c.call('create_map', id=M, name='Patch Bench', size=SIZE, biome='enchanted-forest', folder='test')
            break
        except RuntimeError as error:
            if 'already exists' in str(error):
                break
            if 'check' not in str(error):
                raise
            time.sleep(2)
    for p in c.call('map_patch', map=M, op='list')['patches']:
        c.call('map_patch', map=M, op='delete', id=p['id'])
    c.call('edit', label='Bare, the playable area, the hour held', commands=[
        {'op': 'set', 'document': D, 'pointer': '/playerStarts', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/bases', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/entities', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
        {'op': 'set', 'document': D, 'pointer': '/playable',
         'value': {'x': BORDER, 'z': BORDER, 'width': SIZE - 2 * BORDER, 'height': SIZE - 2 * BORDER}},
        {'op': 'set', 'document': D, 'pointer': '/landscape',
         'value': {'environment': {'hour': 12, 'playing': False}}},
        {'op': 'set', 'document': f'maps/test/{M}.utcm/scenery.json', 'pointer': '/objects', 'value': []},
    ])
    for ramp in reversed(c.call('map_ramps', map=M, op='list')['ramps']):
        c.call('map_ramps', map=M, op='remove', index=ramp['index'])
    blocks('flat')
    for (a, b) in (WEST, EAST):
        blocks('level', level=2, from_=list(a), to=list(b))
        blocks('round', from_=[a[0] - 4, a[1] - 4], to=[b[0] + 4, b[1] + 4])
    blocks('paint', kind='shallow', from_=list(POND[0]), to=list(POND[1]))
    blocks('round', from_=[POND[0][0] - 4, POND[0][1] - 4], to=[POND[1][0] + 4, POND[1][1] + 4])
    blocks('paint', kind='wall', from_=[0, FRAME_Z], to=[SIZE - 1, SIZE - 1])
    # A way up to each plateau.
    for at in [(80, 126), (244, 114)]:
        try:
            c.call('map_ramps', map=M, op='place', at=list(at), width=3, length=3, edges='natural')
        except RuntimeError as error:
            print('no hill at', at, error)
    c.call('edit', label='The starts', commands=[
        {'op': 'set', 'document': D, 'pointer': '/playerStarts', 'value': [
            {'player': i + 1, 'x': x, 'z': z, 'setup': 'setup.ants',
             'mainFort': f'start.player.{i + 1}/main-fort'} for i, (x, z) in enumerate(STARTS)]},
    ])
    for recipe, density, seed, strokes in PATCHES:
        (points, radius), rest = strokes[0], strokes[1:]
        made = c.call('map_patch', map=M, op='create', recipe=recipe, density=density, seed=seed,
                      points=[list(p) for p in points], radius=radius)
        print(made)
        for points, radius in rest:
            print(c.call('map_patch', map=M, op='edit', id=made['id'],
                         points=[list(p) for p in points], radius=radius))
    for x, density in DENSITIES:
        offsets, radius = FRAME_BLOB
        points = [[x + dx, 268 + dz] for dx, dz in offsets]
        print(c.call('map_patch', map=M, op='create', recipe='patch.forest-grove',
                     density=density, seed=7, points=points, radius=radius))
    info = c.call('map_info', map=M)
    print('map check:', info['problems'])
    print(c.call('problems'))
    print(c.call('save', force=True))


def shot(argv):
    import argparse
    p = argparse.ArgumentParser()
    p.add_argument('view', choices=sorted(VIEWS))
    p.add_argument('--out')
    p.add_argument('extra', nargs='*')
    a = p.parse_args(argv)
    camera, pitch, hour = VIEWS[a.view]
    out = a.out or os.path.join(ROOT, 'target', 'shots', f'patch-bench-{a.view}.png')
    os.makedirs(os.path.dirname(out), exist_ok=True)
    cmd = [os.path.join(ROOT, 'target', 'release', 'canopy'), 'shot', '--data', ROOT, '--map', M,
           '--camera', ','.join(str(v) for v in camera), '--pitch', str(pitch), '--hour', str(hour),
           '--out', out] + a.extra
    print(' '.join(cmd))
    subprocess.run(cmd, cwd=ROOT, check=True)


if __name__ == '__main__':
    if sys.argv[1:2] == ['shot']:
        shot(sys.argv[2:])
    else:
        author()
