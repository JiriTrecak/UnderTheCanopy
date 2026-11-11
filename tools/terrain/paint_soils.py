"""Paints a map's ground cell by cell (D125, `terrain/ground.grid`) the way Wood Grave's
reference lays its soils (D161, D163): a starting point to paint over by hand in the block
editor.

    python3 tools/terrain/paint_soils.py <map package> [--open 0] [--damp 19] [--tops 20] [--wet 3]
        [--damp-reach 3] [--cliff-reach 1.6] [--tops-reach 6] [--level 1=1 3=2 ...] [--frame 29]

- the waterbed under water;
- the tops' soil in a wandering band back from every rim, so a narrow island is all of it;
- the damp soil in a wandering band out from every shore and every cliff's foot;
- the open soil everywhere else, or the level's own (`--level n=layer`);
- the forest-floor frame its own soil (`--frame`), the rest of it untouched by the bands;
- with `--edge`, a wandering band of that soil along every rim, cliff foot and shore first;
- `--patch layer,scale,share` soft patches of a soil over the open ground (where its smooth
  noise at that scale is in the top `share`), `--near layer,reach` a wandering band out from
  every cliff foot, shore and the frame's edge: the soft brushes a readable map is made with.

Values are the biome's ground layers (0 the base soil, n its terrain layer n in order:
soil, grass, dirt, waterbed, stones, rock, extras); the defaults are the `wood-grave`
biome's picks. Distances are in cells and run over ground of one level only."""
import argparse, math, os, struct, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import grids

# canopy_content::map::blocks: level n stands at n · LEVEL_HEIGHT metres.
LEVEL_HEIGHT = 3.0
HALO = 16


def noise(x, z, scale, seed):
    """Smooth value noise in 0..1, two octaves."""
    def hash2(i, j):
        h = (i * 374761393 + j * 668265263 + seed * 2147483647) & 0xFFFFFFFF
        h = ((h ^ (h >> 13)) * 1274126177) & 0xFFFFFFFF
        return (h ^ (h >> 16)) / 0xFFFFFFFF

    def value(x, z):
        i, j = math.floor(x), math.floor(z)
        fx, fz = x - i, z - j
        fx, fz = fx * fx * (3 - 2 * fx), fz * fz * (3 - 2 * fz)
        a, b = hash2(i, j), hash2(i + 1, j)
        c, d = hash2(i, j + 1), hash2(i + 1, j + 1)
        return (a + (b - a) * fx) * (1 - fz) + (c + (d - c) * fx) * fz
    return (2 * value(x / scale, z / scale) + value(2 * x / scale, 2 * z / scale)) / 3


def chamfer(span, seeds, group):
    """Distance (cells, 8-connected) from the seed cells, only between cells of one group
    (a level; None never passes)."""
    INF = 1e9
    dist = [0.0 if s else INF for s in seeds]
    passes = ((range(span), ((-1, 0, 1.0), (0, -1, 1.0), (-1, -1, 1.414), (1, -1, 1.414))),
              (range(span - 1, -1, -1), ((1, 0, 1.0), (0, 1, 1.0), (1, 1, 1.414), (-1, 1, 1.414))))
    for order, steps in passes:
        for cz in order:
            row = cz * span
            for cx in order:
                i = row + cx
                g = group[i]
                if g is None:
                    continue
                best = dist[i]
                for dx, dz, w in steps:
                    x, z = cx + dx, cz + dz
                    if 0 <= x < span and 0 <= z < span:
                        j = z * span + x
                        if group[j] == g and dist[j] + w < best:
                            best = dist[j] + w
                dist[i] = best
    return dist


def main():
    p = argparse.ArgumentParser()
    p.add_argument('map')
    p.add_argument('--open', type=int, default=0)
    p.add_argument('--damp', type=int, default=19)
    p.add_argument('--tops', type=int, default=20)
    p.add_argument('--wet', type=int, default=3)
    p.add_argument('--damp-reach', type=float, default=3.0)
    p.add_argument('--cliff-reach', type=float, default=1.6)
    p.add_argument('--tops-reach', type=float, default=6.0)
    p.add_argument('--level', nargs='*', default=[], help="level=layer: a level's own open soil")
    p.add_argument('--frame', type=int, help="the forest-floor frame's soil")
    p.add_argument('--edge', type=int, help='the soil of a band along every rim, cliff foot and shore')
    p.add_argument('--edge-reach', type=float, default=2.5)
    p.add_argument('--patch', nargs='*', default=[],
                   help='layer,scale,share[,seed]: soft patches of a soil over the open ground (scale in cells)')
    p.add_argument('--patch-levels', nargs='*', type=int, default=None, help='the levels patches go on (all)')
    p.add_argument('--near', nargs='*', default=[],
                   help='layer,reach: a wandering band of a soil out from every cliff foot, shore and the frame')
    a = p.parse_args()
    terrain = os.path.join(a.map, 'terrain')
    _, side, _, raw = grids.read(os.path.join(terrain, 'heights.grid'))
    heights = struct.unpack(f'<{side * side}f', raw)
    _, _, _, raw = grids.read(os.path.join(terrain, 'water-heights.grid'))
    water = struct.unpack(f'<{side * side}f', raw)
    span = side - 1
    n = span * span
    levels = {int(k): int(v) for k, v in (r.split('=') for r in a.level)}
    # The forest-floor frame (block kind 2), cell by cell from its columns.
    _, bside, _, braw = grids.read(os.path.join(terrain, 'blocks.grid'))
    frame = [False] * n
    if a.frame is not None:
        for cz in range(span):
            for cx in range(span):
                bi, bj = cx // 4, cz // 4
                frame[cz * span + cx] = braw[4 * (bj * bside + bi) + 1] == 2
    level, wet = [0] * n, [False] * n
    for cz in range(span):
        for cx in range(span):
            corners = [(cz + dz) * side + cx + dx for dz in (0, 1) for dx in (0, 1)]
            i = cz * span + cx
            level[i] = max(0, round(max(heights[c] for c in corners) / LEVEL_HEIGHT))
            wet[i] = any(water[c] > heights[c] for c in corners)

    def neighbours(i):
        cz, cx = divmod(i, span)
        for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            x, z = cx + dx, cz + dz
            if 0 <= x < span and 0 <= z < span:
                yield z * span + x

    dry = [None if wet[i] else level[i] for i in range(n)]
    rim, foot, shore = [False] * n, [False] * n, [False] * n
    for i in range(n):
        if wet[i]:
            continue
        for j in neighbours(i):
            if wet[j]:
                shore[i] = True
            elif level[j] < level[i]:
                rim[i] = True
            elif level[j] > level[i]:
                foot[i] = True
    to_rim = chamfer(span, rim, dry)
    to_foot = chamfer(span, foot, dry)
    to_shore = chamfer(span, shore, dry)
    edge_of_frame = [False] * n
    for i in range(n):
        if not wet[i] and not frame[i] and any(frame[j] for j in neighbours(i)):
            edge_of_frame[i] = True
    to_frame = chamfer(span, edge_of_frame, [None if wet[i] or frame[i] else level[i] for i in range(n)])
    patches = [[float(v) for v in t.split(',')] for t in a.patch]
    nears = [[float(v) for v in t.split(',')] for t in a.near]
    out = bytearray(n)
    for cz in range(span):
        for cx in range(span):
            i = cz * span + cx
            x, z = cx - HALO + 0.5, cz - HALO + 0.5
            if wet[i]:
                out[i] = a.wet
                continue
            if frame[i]:
                out[i] = a.frame
                continue
            band = a.tops_reach * (0.6 + 0.8 * noise(x, z, 9, 211))
            wander = 0.5 + noise(x, z, 7, 223)
            edge = a.edge_reach * (0.6 + 0.8 * noise(x, z, 5, 239))
            if a.edge is not None and min(to_rim[i], to_foot[i], to_shore[i]) < edge:
                out[i] = a.edge
            elif to_rim[i] < band:
                out[i] = a.tops
            elif to_shore[i] < a.damp_reach * wander or to_foot[i] < a.cliff_reach * wander:
                out[i] = a.damp
            else:
                out[i] = levels.get(level[i], a.open)
                if a.patch_levels is None or level[i] in a.patch_levels:
                    for k, t in enumerate(patches):
                        seed = int(t[3]) if len(t) > 3 else 401 + 17 * k
                        if noise(x, z, t[1], seed) > 1.0 - t[2]:
                            out[i] = int(t[0])
                for t in nears:
                    reach = t[1] * (0.5 + noise(x, z, 11, 431))
                    if min(to_foot[i], to_shore[i], to_frame[i]) < reach:
                        out[i] = int(t[0])
    grids.write(os.path.join(terrain, 'ground.grid'), 2, span, span, bytes(out))
    print('painted', span, 'x', span, 'cells')


if __name__ == '__main__':
    main()
