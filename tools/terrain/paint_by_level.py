"""Paints a map's ground cell by cell (D125, `terrain/ground.grid`) from its blocks' levels:
a starting point to paint over by hand in the block editor.

    python3 tools/terrain/paint_by_level.py <map package> [--biome <id>] 1=1 2=0 3=2

Each `level=value` paints that level's cells with the biome's ground layer `value` (0 the
base soil, n its terrain layer n in order: soil, grass, dirt, waterbed, stones, rock,
extras); levels not named keep 0. `--biome` also sets the map's biome."""
import argparse, json, os, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import grids

# canopy_content::map::blocks: level n stands at BASE_HEIGHT + n · LEVEL_HEIGHT metres.
BASE_HEIGHT, LEVEL_HEIGHT = 0.0, 3.0

p = argparse.ArgumentParser()
p.add_argument('map')
p.add_argument('rules', nargs='*')
p.add_argument('--biome')
a = p.parse_args()
rules = {int(k): int(v) for k, v in (r.split('=') for r in a.rules)}
terrain = os.path.join(a.map, 'terrain')
_, side, _, raw = grids.read(os.path.join(terrain, 'heights.grid'))
heights = struct.unpack(f'<{side * side}f', raw)
span = side - 1
out = bytearray(span * span)
# A cell's level from the heights the blocks made (diagonal cuts and all): the level its
# highest corner stands on, so a cliff's top cells keep the plateau's ground.
for cz in range(span):
    for cx in range(span):
        top = max(heights[(cz + dz) * side + cx + dx] for dz in (0, 1) for dx in (0, 1))
        level = max(0, round((top - BASE_HEIGHT) / LEVEL_HEIGHT))
        out[cz * span + cx] = rules.get(level, 0)
grids.write(os.path.join(terrain, 'ground.grid'), 2, span, span, bytes(out))
if a.biome:
    path = os.path.join(a.map, 'map.json')
    text = open(path).read()
    m = json.loads(text)
    old = m['biome']
    text = text.replace(f'"biome": "{old}"', f'"biome": "{a.biome}"', 1)
    assert json.loads(text)['biome'] == a.biome
    open(path, 'w').write(text)
print(f'painted {span}x{span} cells', {k: sum(1 for b in out if b == v) for k, v in rules.items()})
