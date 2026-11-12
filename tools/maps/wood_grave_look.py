"""Dresses Wood Grave Look (`base/maps/showcase/wood-grave-look.utcm`, D163) towards the
whole-map target (`art/styles/target-wood-grave.webp`, its groves take
`target-wood-grave-groves.webp`), through the editor's MCP tools: the Scatter brush
(`map_scatter`, D164) and scenery placements, so everything it lays is ordinary scenery the
editor selects, moves and deletes.

    CANOPY_MCP_PORT=<port> just mcp          # or ./target/release/canopy mcp --data "$PWD"
    CANOPY_MCP_PORT=<port> python3 tools/maps/wood_grave_look.py [phase ...] [--no-save]

Phases (all, in this order, when none is named): `landmarks` (the giant tree and the hand
placed pieces), `frame` (the forest floor round the play area), `giants` (the frame's giant
mushrooms and ferns), `edge` (a wall of young trees and big ferns along the play area's edge), `rims` (moss, clover and stones along every cliff's top and foot),
`banks` (reeds and ferns along the shores), `water` (lily pads and floating leaves),
`groves` (the mushroom pockets on islands and corners). Each phase first takes its own
sets' pieces away, so it can run again.

    python3 tools/maps/wood_grave_look.py shot [--out <png>] [extra shot arguments]

renders the target's view."""
import json, math, os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'terrain'))

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
M = 'wood-grave-look'
PACKAGE = os.path.join(ROOT, 'base', 'maps', 'showcase', f'{M}.utcm')
SCENERY = f'maps/showcase/{M}.utcm/scenery.json'
HALO, BLOCK = 16, 4
# The target's view: the whole map from the south, the frame round it.
VIEW = {'camera': '420,560,5.9', 'pitch': '53', 'hour': '12', 'size': '2000x1250'}

# How far round each giant tree's axis the ground is the forest floor's (its roots).
ROOTS = 205.0
# Substance: the base's deposit nearest player 1's way out of its base, and a contested well
# in each middle basin (player 1's side; each mirrors through the map's middle).
WELL_EXIT = (290.0, 664.0)
WELLS_MIDDLE = [(351.5, 539.5)]
# The expansion behind the natural that takes player 1's third deposit (Jiri: "a third
# substance deposit … somewhere reasonable").
THIRD_WELL_BASE = (221.5, 445.5)
# Player 1's island in its middle basin (each mirrors) and its rough radius, m.
ISLANDS = [(400.0, 520.0)]
ISLAND_RADIUS = 17.0
# Big ferns round player 1's main base (offsets from its hall spot, m; each mirrors).
BASE_FERNS = [(-104, -40), (-112, 6), (-100, 52), (-40, 104)]
# Landscape features (outcrops) on each player's side.
FEATURES = 5
# Creep camps on player 1's side (x, z, tier); each mirrors through the map's middle.
CAMPS = [
    (300.0, 690.0, 'easy'),      # the south pocket natural
    (284.0, 600.0, 'medium'),    # the north pocket natural
    (212.0, 486.0, 'medium'),    # the third
    (440.0, 712.0, 'medium'),    # the south expansion
    (300.0, 370.0, 'medium'),    # the four-mine site
    (506.0, 682.0, 'hard'),      # the far expansion
    (366.0, 552.0, 'hard'),      # the middle well
    (340.0, 640.0, 'easy'),      # creeping, off the road
    (250.0, 540.0, 'easy'),      # creeping, off the road
]
# Block kinds (canopy_content::map::blocks::BlockKind).
GROUND, RAMP, WALL, ROCK, SHALLOW, DEEP = 0, 1, 2, 3, 4, 5


def mains(m):
    """The map's main bases (D167), player 1 first."""
    return sorted((b for b in m['bases'] if b['kind'] == 'main'), key=lambda b: b['player'])


class Columns:
    """The map's block columns: what each is (frame, open ground at a level, water,
    sloped), and distances over them."""

    def __init__(self):
        import grids
        _, side, _, raw = grids.read(os.path.join(PACKAGE, 'terrain', 'blocks.grid'))
        self.side = side
        self.level = [raw[4 * i] for i in range(side * side)]
        self.kind = [raw[4 * i + 1] for i in range(side * side)]
        m = json.load(open(os.path.join(PACKAGE, 'map.json')))
        self.size = m['size']
        self.playable = m['playable']

    def at(self, i, j):
        if not (0 <= i < self.side and 0 <= j < self.side):
            return None
        return self.kind[j * self.side + i], self.level[j * self.side + i]

    def centre(self, i, j):
        return (-HALO + BLOCK * i + 2.0, -HALO + BLOCK * j + 2.0)

    def column(self, x, z):
        return int((x + HALO) // BLOCK), int((z + HALO) // BLOCK)

    def frame(self, i, j):
        c = self.at(i, j)
        return c is not None and c[0] == WALL

    def water(self, i, j):
        c = self.at(i, j)
        return c is not None and c[0] in (SHALLOW, DEEP)

    def open(self, i, j):
        c = self.at(i, j)
        return c is not None and c[0] == GROUND

    def distance(self, inside):
        """Columns' chamfer distance (in columns) to the nearest column outside `inside`."""
        n = self.side
        INF = 10 ** 6
        d = [0 if not inside(i % n, i // n) else INF for i in range(n * n)]
        for order, steps in ((range(n), ((-1, 0, 1), (0, -1, 1), (-1, -1, 1.4), (1, -1, 1.4))),
                             (range(n - 1, -1, -1), ((1, 0, 1), (0, 1, 1), (1, 1, 1.4), (-1, 1, 1.4)))):
            for j in order:
                for i in order:
                    k = j * n + i
                    if d[k] == 0:
                        continue
                    for di, dj, w in steps:
                        a, b = i + di, j + dj
                        if 0 <= a < n and 0 <= b < n:
                            d[k] = min(d[k], d[b * n + a] + w)
        return d

    def edges(self, test):
        """Columns where `test(here, neighbour)` holds for a 4-neighbour: edge columns."""
        out = []
        for j in range(self.side):
            for i in range(self.side):
                for di, dj in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                    if test((i, j), (i + di, j + dj)):
                        out.append((i, j))
                        break
        return out


def chains(points, gap):
    """Orders points into polylines, nearest next, breaking where the next is over `gap`."""
    left = list(points)
    out = []
    while left:
        chain = [left.pop(0)]
        while left:
            x, z = chain[-1]
            k = min(range(len(left)), key=lambda n: (left[n][0] - x) ** 2 + (left[n][1] - z) ** 2)
            if math.hypot(left[k][0] - x, left[k][1] - z) > gap:
                break
            chain.append(left.pop(k))
        out.append(chain)
    return out


def smooth(x, z, scale, seed):
    """Smooth value noise in 0..1 (as tools/terrain/paint_soils.py's)."""
    def hash2(i, j):
        h = (i * 374761393 + j * 668265263 + seed * 2147483647) & 0xFFFFFFFF
        h = ((h ^ (h >> 13)) * 1274126177) & 0xFFFFFFFF
        return (h ^ (h >> 16)) / 0xFFFFFFFF
    i, j = math.floor(x / scale), math.floor(z / scale)
    fx, fz = x / scale - i, z / scale - j
    fx, fz = fx * fx * (3 - 2 * fx), fz * fz * (3 - 2 * fz)
    a, b, c, d = hash2(i, j), hash2(i + 1, j), hash2(i, j + 1), hash2(i + 1, j + 1)
    return (a + (b - a) * fx) * (1 - fz) + (c + (d - c) * fx) * fz


def thin(points, spacing):
    kept = []
    for p in points:
        if all(math.hypot(p[0] - q[0], p[1] - q[1]) >= spacing for q in kept):
            kept.append(p)
    return kept


class Dresser:
    def __init__(self):
        import mcp
        self.c = mcp.Client()
        self.cols = Columns()
        self.seed = 1

    def scatter(self, set_, points, **kw):
        self.seed += 1
        args = dict(map=M, op='scatter', set=set_, points=[[round(x, 2), round(z, 2)] for x, z in points],
                    seed=kw.pop('seed', self.seed), **kw)
        try:
            return self.c.call('map_scatter', **args).get('laid', 0)
        except RuntimeError as e:
            if 'nothing' in str(e).lower() or 'no piece' in str(e).lower():
                return 0
            raise

    def erase(self, set_):
        """Takes the set's pieces away over the whole map (a serpentine stroke)."""
        lo, hi = -HALO, self.cols.size + HALO
        path, row = [], 0
        z = lo
        while z <= hi:
            xs = (lo, hi) if row % 2 == 0 else (hi, lo)
            path += [[xs[0], z], [xs[1], z]]
            z += 56
            row += 1
        r = self.c.call('map_scatter', map=M, op='erase', set=set_, points=path, radius=32)
        return r.get('erased', 0)

    def objects(self):
        return self.c.call('read_document', document=SCENERY)['value']['objects']

    # ---- phases ---------------------------------------------------------------------

    def landmarks(self):
        """The giant tree in the frame's top-left corner, its roots reaching onto play
        (D163: the axis 112 m or more from the play area's edge keeps them low there)."""
        objs = [o for o in self.objects() if not o.get('id', '').startswith('look-')]
        p = self.cols.playable
        # Beside the play area's left edge near its top, as large as the target draws it
        # (its trunk about 120 m across); the trunk's axis sits (−6, −11) m × scale from the
        # model's pivot.
        scale = 2.2
        axis = (p['x'] - 135.0, p['z'] + 20.0)
        placed = [
            {'id': 'look-giant-tree', 'asset': 'scenery.wood-grave-giant-tree', 'x': axis[0] + 6.0 * scale,
             'z': axis[1] + 11.0 * scale, 'elevation': 0, 'yaw': 0.6, 'scale': scale, 'heightMode': 'terrain',
             'visible': True, 'locked': False},
        ]
        # The target's other landmarks: giant trunks receding into the light at the top
        # right, a cluster of big pale mushrooms in the frame's bottom middle.
        def piece(name, asset, x, z, scale, yaw):
            return {'id': f'look-{name}', 'asset': asset, 'x': x, 'z': z, 'elevation': 0, 'yaw': yaw,
                    'scale': scale, 'heightMode': 'terrain', 'visible': True, 'locked': False}
        size = self.cols.size
        right, bottom = p['x'] + p['width'], p['z'] + p['height']
        placed += [
            piece('trunk-a', 'scenery.giants-beech-trunk', right + 95, p['z'] - 120, 0.75, 0.4),
            piece('trunk-b', 'scenery.giants-beech-trunk', right + 120, p['z'] + 40, 0.6, 2.1),
            piece('trunk-c', 'scenery.giants-beech-trunk', right - 60, p['z'] - 150, 0.55, 4.0),
            piece('mushroom-a', 'scenery.giants-porcini', p['x'] + 240, bottom + 70, 0.75, 0.3),
            piece('mushroom-b', 'scenery.giants-porcini', p['x'] + 268, bottom + 84, 0.55, 1.9),
            piece('mushroom-c', 'scenery.wood-grave-mushroom-giant-twin', p['x'] + 300, bottom + 62, 0.6, 3.3),
            piece('mushroom-d', 'scenery.giants-porcini', right + 40, p['z'] + 260, 0.7, 5.1),
            piece('mushroom-e', 'scenery.wood-grave-mushroom-giant', right + 55, p['z'] + 300, 0.8, 0.9),
            piece('mushroom-f', 'scenery.giants-porcini', p['x'] - 60, p['z'] + 330, 0.65, 2.6),
        ]
        # Its twin across the map's middle (Jiri: two landmarks), as the map mirrors its
        # starts through a point.
        m = json.load(open(os.path.join(PACKAGE, 'map.json')))
        s1, s2 = mains(m)[0], mains(m)[1]
        cx, cz = s1['x'] + s2['x'], s1['z'] + s2['z']
        tree = placed[0]
        placed.insert(1, dict(tree, id='look-giant-tree-2', x=round(cx - tree['x'], 2), z=round(cz - tree['z'], 2),
                              yaw=round((tree['yaw'] + math.pi) % (2 * math.pi), 3)))
        placed = [o for o in placed if -16 < o['x'] < size + 16 and -16 < o['z'] < size + 16]
        # The expansions under the trees' roots go (Jiri): every mine and deposit within
        # 215 m of either trunk's axis.
        axes = [axis, (cx - axis[0], cz - axis[1])]
        D = f'maps/showcase/{M}.utcm/map.json'
        entities = m['entities']
        kept = [e for e in entities
                if all(math.hypot(e['position']['x'] - a, e['position']['y'] - b) >= 215 for a, b in axes)]
        self.c.call('edit', label='Wood Grave Look: landmarks', commands=[
            {'op': 'set', 'document': SCENERY, 'pointer': '/objects', 'value': objs + placed},
            {'op': 'set', 'document': D, 'pointer': '/entities', 'value': kept}])
        # The ground under the roots is the forest floor's, so nothing walks under them
        # (Jiri: a great division between what is walkable and what is not).
        for a, b in axes:
            ring = [[round(a + ROOTS * math.cos(t * math.pi / 24), 1), round(b + ROOTS * math.sin(t * math.pi / 24), 1)]
                    for t in range(48)]
            self.c.call('map_blocks', map=M, op='paint', kind='wall', points=ring, fill=True)
        print('landmarks', len(placed), 'placed;', len(entities) - len(kept), 'entities under the roots removed')
        problems = self.c.call('problems')['problems']
        if problems:
            raise RuntimeError(f'the roots close the map: {problems}')

    def frame_dabs(self, radii=(32, 18, 10, 6)):
        """Dabs that cover the frame, each wholly on it: the largest brush that fits, then
        smaller ones nearer play."""
        cols = self.cols
        dist = cols.distance(cols.frame)
        dabs = []
        for r in radii:
            step = r * 1.5
            z = -HALO + r
            while z < cols.size + HALO - r * 0.5:
                x = -HALO + r
                while x < cols.size + HALO - r * 0.5:
                    i, j = cols.column(x, z)
                    if cols.frame(i, j):
                        d = dist[j * cols.side + i] * BLOCK - 2.0
                        if d >= r and all(math.hypot(x - a, z - b) >= ra * 0.95 for a, b, ra in dabs):
                            dabs.append((x, z, r))
                    x += step
                z += step
        return dabs

    def frame(self):
        n = self.erase('scatter.forest-floor')
        laid = 0
        for x, z, r in self.frame_dabs():
            laid += self.scatter('scatter.forest-floor', [(x, z)], radius=r, density=0.9, scale=[1.0, 2.2])
        print('frame: erased', n, 'laid', laid)

    def giants(self):
        n = self.erase('scatter.forest-giants')
        laid = 0
        bottom = self.cols.playable['z'] + self.cols.playable['height']
        for x, z, r in self.frame_dabs(radii=(32,)):
            # Nothing tall in the strip between play and the camera: it would stand in front.
            if z > bottom - 10:
                continue
            laid += self.scatter('scatter.forest-giants', [(x, z)], radius=r, density=0.3, scale=[0.75, 1.3])
        print('giants: erased', n, 'laid', laid)

    def rim_chains(self):
        cols = self.cols
        tops =cols.edges(lambda a, b: (cols.at(*a) or (9, 0))[0] == GROUND and cols.at(*b) is not None
                          and cols.at(*b)[0] != RAMP and cols.at(*b)[1] < cols.at(*a)[1])
        feet = cols.edges(lambda a, b: (cols.at(*a) or (9, 0))[0] == GROUND and cols.at(*b) is not None
                          and cols.at(*b)[0] in (GROUND, WALL) and cols.at(*b)[1] > cols.at(*a)[1])
        pts = lambda cs: thin([cols.centre(i, j) for i, j in cs], 6.0)
        return chains(pts(tops), 14.0), chains(pts(feet), 14.0)

    def rims(self):
        for s in ('scatter.mossy-rim', 'scatter.rim-stones', 'scatter.clover', 'scatter.rim-bead'):
            self.erase(s)
        tops, feet = self.rim_chains()
        laid = {}
        for chain in tops:
            laid['moss'] = laid.get('moss', 0) + self.scatter('scatter.mossy-rim', chain, radius=7, density=0.6, mode='rim', reach=3, scale=[1.0, 1.8])
            laid['stones'] = laid.get('stones', 0) + self.scatter('scatter.rim-stones', chain, radius=6, density=0.7, mode='rim', reach=2, scale=[1.2, 2.4])
            laid['bead'] = laid.get('bead', 0) + self.scatter('scatter.rim-bead', chain, radius=5, density=0.85, mode='rim', reach=1.2)
        for chain in feet:
            laid['foot stones'] = laid.get('foot stones', 0) + self.scatter('scatter.rim-stones', chain, radius=7, density=0.7, mode='foot', reach=3, scale=[1.2, 2.4])
        print('rims', laid, len(tops), 'top chains', len(feet), 'foot chains')

    def edge(self):
        """A wall of growth along the play area's edge, on the frame's side: young trees,
        saplings and big ferns 10–20 m in, so the frame reads as closed from far away."""
        for s in ('scatter.edge-trees', 'scatter.big-ferns'):
            self.erase(s)
        cols = self.cols
        dist = cols.distance(cols.frame)
        band = [cols.centre(i, j) for j in range(cols.side) for i in range(cols.side)
                if cols.frame(i, j) and 2.5 <= dist[j * cols.side + i] <= 4.5]
        laid = {'trees': 0, 'ferns': 0}
        for chain in chains(thin(band, 8.0), 20.0):
            laid['trees'] += self.scatter('scatter.edge-trees', chain, radius=10, density=0.55)
            laid['ferns'] += self.scatter('scatter.big-ferns', chain, radius=12, density=0.3)
        print('edge', laid)

    def mirror(self):
        """The point the map's starts mirror through: (x, z) -> (mx - x, mz - z)."""
        m = json.load(open(os.path.join(PACKAGE, 'map.json')))
        s1, s2 = mains(m)[0], mains(m)[1]
        return s1['x'] + s2['x'], s1['z'] + s2['z']

    OPPOSITE = {'n': 's', 's': 'n', 'e': 'w', 'w': 'e', 'ne': 'sw', 'sw': 'ne', 'nw': 'se', 'se': 'nw'}

    def bases(self):
        """The bases (D167) mirrored exactly: player 1's main and the expansions on its
        half, and their twins through the map's middle, the fruit turned about."""
        D = f'maps/showcase/{M}.utcm/map.json'
        m = self.c.call('read_document', document=D)['value']
        mx, mz = self.mirror()
        p1 = mains(m)[0]
        mine = [p1]
        ex = [b for b in m['bases'] if b['kind'] == 'expansion']
        for b in ex:
            twin = min((c for c in ex if c is not b), key=lambda c: math.hypot(c['x'] - (mx - b['x']), c['z'] - (mz - b['z'])))
            if math.hypot(b['x'] - p1['x'], b['z'] - p1['z']) < math.hypot(twin['x'] - p1['x'], twin['z'] - p1['z']):
                mine.append(b)
        out = []
        for n, b in enumerate(mine):
            a = dict(b, id=f'base.{2 * n + 1}')
            t = dict(b, id=f'base.{2 * n + 2}', x=mx - b['x'], z=mz - b['z'], turn=self.OPPOSITE[b['turn']])
            if b['kind'] == 'main':
                t['player'] = 2
            out += [a, t]
        # The camps go too (the camps phase lays them again round the new bases).
        members = {mm for c in m.get('camps', []) for mm in c['members']}
        self.c.call('edit', label='Wood Grave Look: bases mirrored', commands=[
            {'op': 'set', 'document': D, 'pointer': '/bases', 'value': out},
            {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
            {'op': 'set', 'document': D, 'pointer': '/entities',
             'value': [e for e in m['entities'] if e['id'] not in members]}])
        # Where the map's ground is not quite symmetric, a twin that cannot stand is
        # nudged by whole blocks to the nearest place that takes it.
        nudged = []
        for k, base in enumerate(out):
            if not any(base['id'] + ':' in p['message'] for p in self.c.call('problems')['problems']):
                continue
            x0, z0 = base['x'], base['z']
            steps = sorted(((dx, dz) for dx in range(-12, 13, 4) for dz in range(-12, 13, 4) if (dx, dz) != (0, 0)),
                           key=lambda d: math.hypot(*d))
            for dx, dz in steps:
                out[k] = dict(base, x=x0 + dx, z=z0 + dz)
                self.c.call('edit', label='Wood Grave Look: a base nudged', commands=[
                    {'op': 'set', 'document': D, 'pointer': '/bases', 'value': out}])
                if not any(base['id'] + ':' in p['message'] for p in self.c.call('problems')['problems']):
                    nudged.append((base['id'], dx, dz))
                    break
            else:
                raise RuntimeError(f'bases: {base["id"]} stands nowhere near its twin')
        problems = self.c.call('problems')['problems']
        if problems:
            raise RuntimeError(f'bases: {problems}')
        print('bases:', len(out), 'mirrored; nudged', nudged)

    def wells(self):
        """Substance (Jiri): never in a main base. One deposit at each player's natural
        expansion, a third further out at the expansion behind it, and the contested well
        in each middle basin; mirrored. Each sits beside its expansion's hall spot, on the
        first side the map check takes (clear of the fruit and its lane)."""
        D = f'maps/showcase/{M}.utcm/map.json'
        m = self.c.call('read_document', document=D)['value']
        mx, mz = self.mirror()
        p1 = mains(m)[0]
        deposits = [e for e in m['entities'] if e['definition'] == 'building.neutral.corrupted-root']
        others = [e for e in m['entities'] if e['definition'] != 'building.neutral.corrupted-root']
        template = dict(deposits[0])
        def deposit(n, x, z):
            return dict(template, id=f'deposit.well-{n}', position={'x': x, 'y': z})
        mine = [b for b in m['bases'] if b['kind'] == 'expansion' and
                math.hypot(b['x'] - p1['x'], b['z'] - p1['z']) < math.hypot(b['x'] - (mx - p1['x']), b['z'] - (mz - p1['z']))]
        exit_ = WELL_EXIT
        natural = min(mine, key=lambda b: math.hypot(b['x'] - exit_[0], b['z'] - exit_[1]))
        third = THIRD_WELL_BASE and min(mine, key=lambda b: math.hypot(b['x'] - THIRD_WELL_BASE[0], b['z'] - THIRD_WELL_BASE[1]))
        fixed = [deposit(5 + 2 * n, x, z) for n, (x, z) in enumerate(WELLS_MIDDLE)]
        fixed += [deposit(6 + 2 * n, mx - x, mz - z) for n, (x, z) in enumerate(WELLS_MIDDLE)]
        cx, cz = mx / 2, mz / 2
        kept = []
        for n, base in enumerate((natural, third)):
            sides = [(dx, dz) for dx in (-26, -6, 26) for dz in (-26, -6, 26) if (dx, dz) != (-6, -6)]
            # Towards the map's middle first: the well faces the fighting, not the frame.
            sides.sort(key=lambda d: math.hypot(base['x'] + d[0] - cx, base['z'] + d[1] - cz))
            for dx, dz in sides:
                x, z = base['x'] + dx, base['z'] + dz
                pair = [deposit(1 + 2 * n, x, z), deposit(2 + 2 * n, mx - x, mz - z)]
                self.c.call('edit', label='Wood Grave Look: substance wells', commands=[
                    {'op': 'set', 'document': D, 'pointer': '/entities', 'value': others + kept + pair + fixed}])
                if not self.c.call('problems')['problems']:
                    kept += pair
                    break
                self.c.call('undo')
            else:
                raise RuntimeError(f'wells: no side of {base["id"]} takes a deposit')
        self.c.call('edit', label='Wood Grave Look: substance wells', commands=[
            {'op': 'set', 'document': D, 'pointer': '/entities', 'value': others + kept + fixed}])
        problems = self.c.call('problems')['problems']
        if problems:
            raise RuntimeError(f'wells: {problems}')
        print('wells:', len(kept) + len(fixed), 'deposits at', natural['id'], third['id'], 'and the middle')

    def camps(self):
        """Creep camps as a Warcraft III 1v1 map has them (Blizzard's melee guidelines: easy
        near the start, harder towards the contested middle, tucked off the roads, every
        expansion guarded, the same for both players): two easy camps for each player to
        creep, a guard at every expansion, hard camps at the far expansions and the middle
        wells. Laid with the editor's camp tool, mirrored through the map's middle."""
        D = f'maps/showcase/{M}.utcm/map.json'
        m = self.c.call('read_document', document=D)['value']
        camp_ids = {c['id'] for c in m.get('camps', [])}
        members = {mm for c in m.get('camps', []) for mm in c['members']}
        self.c.call('edit', label='Wood Grave Look: camps cleared', commands=[
            {'op': 'set', 'document': D, 'pointer': '/camps', 'value': []},
            {'op': 'set', 'document': D, 'pointer': '/entities',
             'value': [e for e in m['entities'] if e['id'] not in members]}])
        mx, mz = self.mirror()
        placed = 0
        cx, cz = mx / 2, mz / 2
        for x, z, tier in CAMPS:
            for px, pz in ((x, z), (mx - x, mz - z)):
                # Where its creeps overlap a mine or close a way, nudge it towards the middle.
                for step in range(8):
                    d = math.hypot(cx - px, cz - pz) or 1
                    tx, tz = px + (cx - px) / d * 4 * step, pz + (cz - pz) / d * 4 * step
                    try:
                        self.c.call('map_place', map=M, kind='camp', x=tx, z=tz, tier=tier)
                    except RuntimeError as e:
                        continue
                    if not self.c.call('problems')['problems']:
                        placed += 1
                        break
                    self.c.call('undo')
                else:
                    print('  no camp near', (px, pz), tier)
        problems = self.c.call('problems')['problems']
        if problems:
            raise RuntimeError(f'camps: {problems}')
        print('camps:', placed, 'placed')

    def features(self):
        """A landscape feature here and there (Jiri's references): mossy boulder outcrops
        tucked against cliff feet, well apart, clear of starts, mines and camps; mirrored
        through the map's middle; any the map check refuses is dropped."""
        objs = [o for o in self.objects() if not o.get('id', '').startswith('look-feature-')]
        m = json.load(open(os.path.join(PACKAGE, 'map.json')))
        avoid = [(s['x'], s['z'], 60.0) for s in mains(m)]
        avoid += [(e['position']['x'], e['position']['y'], 24.0) for e in m['entities']]
        avoid += [(c['home']['x'], c['home']['y'], 24.0) for c in m.get('camps', [])]
        mx, mz = self.mirror()
        _, feet = self.rim_chains()
        spots = []
        for chain in feet:
            for x, z in chain[::4]:
                if (x + z) > (mx + mz) / 2:  # player 1's half; the rest mirror
                    continue
                if any(math.hypot(x - a, z - b) < r for a, b, r in avoid):
                    continue
                if all(math.hypot(x - a, z - b) >= 150 for a, b in spots):
                    spots.append((x, z))
        placed = []
        for k, (x, z) in enumerate(spots[:FEATURES]):
            parts = [('rock-boulder-' + 'abcd'[k % 4], 0, 0, 2.0 + 0.3 * (k % 3)),
                     ('rock-spire-' + 'abc'[k % 3], 4.5, -2.0, 1.6),
                     ('rock-stone-' + 'abcdef'[k % 6], -3.5, 3.0, 1.8),
                     ('moss-cushion', 2.0, 3.5, 1.4), ('fern-upright', -2.5, -3.0, 1.2)]
            for n, (piece, dx, dz, sc) in enumerate(parts):
                for side, (px, pz) in enumerate(((x + dx, z + dz), (mx - x - dx, mz - z - dz))):
                    placed.append({'id': f'look-feature-{k}-{n}-{side}', 'asset': f'scenery.wood-grave-{piece}',
                                   'x': round(px, 2), 'z': round(pz, 2), 'elevation': 0,
                                   'yaw': round((k * 1.3 + n * 0.7 + side * math.pi) % 6.28, 3), 'scale': sc,
                                   'heightMode': 'terrain', 'visible': True, 'locked': False})
        kept = self.keep_playable(objs, placed, 'Wood Grave Look: features')
        print('features:', len(spots[:FEATURES]), 'outcrops a side,', len(kept), 'pieces,', len(placed) - len(kept), 'dropped')

    def shoreline(self):
        """The frame's bank with the water, which runs along the play area's straight edge,
        made organic: wiggly strokes of forest floor painted cell by cell a few metres into
        the water (block paint: kinds at any angle, levels untouched)."""
        cols = self.cols
        pts = []
        for j in range(cols.side):
            for i in range(cols.side):
                if not cols.frame(i, j):
                    continue
                for di, dj in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                    if cols.water(i + di, j + dj):
                        x, z = cols.centre(i, j)
                        pts.append((x + 2.0 * di, z + 2.0 * dj, di, dj))
        laid = 0
        # A wandering line along the bank, pushed into the water by smooth noise.
        for chain in chains(thin([(p[0], p[1]) for p in pts], 3.0), 6.0):
            if len(chain) < 3:
                continue
            look = {(round(p[0]), round(p[1])): (p[2], p[3]) for p in pts}
            stroke = []
            for x, z in chain:
                di, dj = look.get((round(x), round(z)), (0, 0))
                push = 3.0 + 9.0 * smooth(x, z, 31, 503)
                stroke.append([round(x + di * push, 2), round(z + dj * push, 2)])
            self.c.call('map_blocks', map=M, op='cells', kind='wall', points=stroke, radius=3.5)
            laid += 1
        print('shoreline:', laid, 'strokes')

    def protected(self):
        """Places a bend or a hill keeps away from: bases' halls and fruit, deposits, camps."""
        m = self.c.call('read_document', document=f'maps/showcase/{M}.utcm/map.json')['value']
        pts = [(b['x'], b['z'], 52.0) for b in m['bases']]
        pts += [(e['position']['x'], e['position']['y'], 30.0) for e in m['entities']
                if e['definition'] == 'building.neutral.corrupted-root']
        pts += [(c['home']['x'], c['home']['y'], 24.0) for c in m.get('camps', [])]
        return pts

    def bends(self):
        """The play area's outer edge, a straight box, bent (Jiri: "there should be bends
        in them … maybe there is some cove"). Along the box's west and south sides (the
        other two mirrored), smooth noise picks broad stretches: where it is high the
        forest floor bulges out over the water (as far as the water reaches, never onto
        ground), where it is low the water reaches back into the forest floor as a cove
        (both are level 1, so only the kind changes). A stroke the map check refuses is
        taken back."""
        cols = self.cols
        pl = cols.playable
        x0, z0, x1, z1 = pl['x'], pl['z'], pl['x'] + pl['width'], pl['z'] + pl['height']
        mx, mz = self.mirror()

        def kind(x, z):
            c = cols.at(*cols.column(x, z))
            return c[0] if c else None

        sides = [((x0, z1), (x0, z0), (1, 0), 71), ((x0, z1), (x1, z1), (0, -1), 73)]  # west, south
        made = {'bulges': 0, 'coves': 0, 'refused': 0}
        for (ax, az), (bx, bz), (nx, nz), seed in sides:
            length = math.hypot(bx - ax, bz - az)
            ux, uz = (bx - ax) / length, (bz - az) / length
            t = 4.0
            while t < length - 4.0:
                px, pz = ax + ux * t, az + uz * t
                n = smooth(t, seed * 7.0, 70.0, seed)
                stroke, paint = None, None
                if n > 0.52:
                    # How far the water reaches in from here: the bulge never passes it.
                    reach = 0.0
                    while reach < 60 and kind(px + nx * (reach + 2), pz + nz * (reach + 2)) in (SHALLOW, DEEP):
                        reach += 2.0
                    depth = min(reach - 4.0, 50.0 * (n - 0.52) / 0.48)
                    if depth >= 5:
                        stroke, paint, r = [(px, pz), (px + nx * depth * 0.6, pz + nz * depth * 0.6), (px + nx * depth, pz + nz * depth)], 'wall', 3.0 + depth * 0.3
                elif n < 0.34 and kind(px + nx * 3, pz + nz * 3) in (SHALLOW, DEEP):
                    # A cove: the water runs deep into the forest floor along a curving
                    # inlet that narrows to its end, so it ends as a creek would, not cut.
                    depth = 22.0 + 70.0 * (0.34 - n) / 0.34
                    bend = (smooth(t, 9.0, 41.0, seed + 5) - 0.5) * 1.4
                    pts, d, hx, hz = [], 0.0, -nx, -nz
                    x, z = px + nx * 3, pz + nz * 3
                    while d <= depth:
                        pts.append((x, z, 3.0 + 9.0 * (1.0 - d / depth) ** 0.8))
                        a = bend * (d / depth)
                        dx, dz = hx * math.cos(a) - hz * math.sin(a), hx * math.sin(a) + hz * math.cos(a)
                        x, z, d = x + dx * 6.0, z + dz * 6.0, d + 6.0
                    stroke, paint = pts, 'deep'
                if stroke:
                    if paint == 'wall':
                        segs = [(stroke, r)]
                    else:
                        # Tapered: each step its own short stroke at its own width.
                        segs = [([(a[0], a[1]), (b[0], b[1])], a[2]) for a, b in zip(stroke, stroke[1:])]
                    calls = 0
                    for pts, rr in segs:
                        for st in (pts, [(mx - x, mz - z) for x, z in pts]):
                            self.c.call('map_blocks', map=M, op='cells', kind=paint,
                                        points=[[round(x, 2), round(z, 2)] for x, z in st], radius=round(rr, 1))
                            calls += 1
                    if self.c.call('problems')['problems']:
                        for _ in range(calls):
                            self.c.call('undo')
                        made['refused'] += 1
                    else:
                        made['bulges' if paint == 'wall' else 'coves'] += 1
                t += 6.0
        print('bends:', made)

    def frame_level(self):
        """The forest floor lies at one level: strips of it left a level up round the main
        bases stood as straight cliffs, the box Jiri saw. Nobody walks there, so they go
        down to the frame's own level (a run of columns per stroke)."""
        cols = self.cols
        runs = 0
        for j in range(cols.side):
            i = 0
            while i < cols.side:
                c = cols.at(i, j)
                if c and c[0] == WALL and c[1] >= 2:
                    a = i
                    while i + 1 < cols.side and (cols.at(i + 1, j) or (9, 0))[0] == WALL and cols.at(i + 1, j)[1] >= 2:
                        i += 1
                    x0, z0 = -HALO + BLOCK * a, -HALO + BLOCK * j
                    x1 = -HALO + BLOCK * i
                    self.c.call('map_blocks', map=M, op='level', level=1,
                                **{'from': [x0 + 0.1, z0 + 0.1], 'to': [x1 + 3.9, z0 + 3.9]})
                    runs += 1
                i += 1
        problems = self.c.call('problems')['problems']
        if problems:
            raise RuntimeError(f'frame level: {problems}')
        print('frame level:', runs, 'runs lowered')

    def islands(self):
        """Two raised islands in the middle basins (Jiri: "a little bit bigger patch that
        cannot be traversed in the middle … maybe a cliff, and on top of that cliff, that
        patch"): a wandering round outline lifted a level, no ramp up, so armies go round;
        the patches phase grows a grove on each."""
        mx, mz = self.mirror()
        for x, z in ISLANDS:
            for cx, cz in ((x, z), (mx - x, mz - z)):
                pts = []
                for k in range(14):
                    a = k / 14 * math.tau
                    r = ISLAND_RADIUS * (0.8 + 0.4 * smooth(math.cos(a) * 30 + x, math.sin(a) * 30 + z, 25.0, 333))
                    # Point symmetry: the twin's outline is the first one turned about.
                    sx, sz = (math.cos(a), math.sin(a)) if (cx, cz) == (x, z) else (-math.cos(a), -math.sin(a))
                    pts.append([round(cx + sx * r, 2), round(cz + sz * r, 2)])
                self.c.call('map_blocks', map=M, op='raise', points=pts, fill=True)
        problems = self.c.call('problems')['problems']
        if problems:
            raise RuntimeError(f'islands: {problems}')
        print('islands: 2 raised')

    def base_ferns(self):
        """A few big ferns round each main base's plateau, on its frame side, so the base
        sits in a forest (Jiri: "maybe you put some bigger ferns maybe around the base")."""
        m = self.c.call('read_document', document=f'maps/showcase/{M}.utcm/map.json')['value']
        mx, mz = self.mirror()
        objs = [o for o in self.objects() if not o.get('id', '').startswith('look-base-fern-')]
        p1 = mains(m)[0]
        ferns = ('scenery.giants-fern-crown', 'scenery.giants-bracken', 'scenery.giants-harts-tongue', 'scenery.giants-fern-frond')
        placed = []
        for k, (dx, dz) in enumerate(BASE_FERNS):
            for side, (x, z) in enumerate(((p1['x'] + dx, p1['z'] + dz), (mx - p1['x'] - dx, mz - p1['z'] - dz))):
                placed.append({'id': f'look-base-fern-{k}-{side}', 'asset': ferns[k % len(ferns)], 'x': round(x, 2),
                               'z': round(z, 2), 'elevation': 0, 'yaw': round((k * 1.7 + side * math.pi) % math.tau, 3),
                               'scale': round(0.5 + 0.08 * (k % 3), 2), 'heightMode': 'terrain', 'visible': True, 'locked': False})
        kept = self.keep_playable(objs, placed, 'Wood Grave Look: ferns round the bases')
        print('base ferns:', len(kept), 'of', len(placed))

    def moat(self):
        """Each main base stands on an island (Jiri: "the main base is fully run around by
        water … the backside of it is also water, deeper and longer"): the forest floor
        round the base's plateau, on its frame side, becomes deep water out to a wandering
        25–40 m, joining the water before and behind it. Frame and water are both level 1,
        so only the kind changes; mirrored."""
        cols = self.cols
        m = json.load(open(os.path.join(PACKAGE, 'map.json')))
        p1 = mains(m)[0]
        mx, mz = self.mirror()
        # The plateau: the open ground at the start's level joined to it.
        start = cols.column(p1['x'], p1['z'])
        level = cols.at(*start)[1]
        plateau, todo = {start}, [start]
        while todo:
            i, j = todo.pop()
            for di, dj in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                n = (i + di, j + dj)
                c = cols.at(*n)
                if n not in plateau and c and c[0] == GROUND and c[1] == level:
                    plateau.add(n)
                    todo.append(n)
        cells = [cols.centre(i, j) for i, j in plateau]
        n = 0
        for j in range(cols.side):
            for i in range(cols.side):
                # Every column round the plateau but open ground and ramps becomes deep
                # water, cell by cell, so no strip of painted forest floor (the shoreline's
                # and the bends' strokes) stays standing in it (Jiri: "make it purely water").
                c = cols.at(i, j)
                if not c or c[0] in (GROUND, RAMP):
                    continue
                x, z = cols.centre(i, j)
                d = min(math.hypot(x - a, z - b) for a, b in cells)
                reach = 42.0 + 14.0 * smooth(x, z, 37.0, 919)
                if d <= reach:
                    for px, pz in ((x, z), (mx - x, mz - z)):
                        self.c.call('map_blocks', map=M, op='cells', kind='deep',
                                    points=[[round(px, 2), round(pz, 2)]], radius=2.9)
                    n += 1
        # Small islands of ground left standing in the moat (a column or a few, cut off
        # from play) go down to the water's level and under it.
        seen, sunk = set(), 0
        for j in range(cols.side):
            for i in range(cols.side):
                c = cols.at(i, j)
                if (i, j) in seen or not c or c[0] != GROUND or (i, j) in plateau:
                    continue
                comp, todo = {(i, j)}, [(i, j)]
                while todo:
                    a, b = todo.pop()
                    for di, dj in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                        q = (a + di, b + dj)
                        cq = cols.at(*q)
                        if q not in comp and cq and cq[0] == GROUND and cq[1] == c[1] and q not in plateau:
                            comp.add(q)
                            todo.append(q)
                seen |= comp
                if len(comp) > 16:
                    continue
                pts = [cols.centre(*q) for q in comp]
                if min(min(math.hypot(x - a, z - b) for a, b in cells) for x, z in pts) > 95:
                    continue
                for x, z in pts:
                    for px, pz in ((x, z), (mx - x, mz - z)):
                        self.c.call('map_blocks', map=M, op='level', level=1,
                                    **{'from': [px - 1.9, pz - 1.9], 'to': [px + 1.9, pz + 1.9]})
                        self.c.call('map_blocks', map=M, op='cells', kind='deep',
                                    points=[[round(px, 2), round(pz, 2)]], radius=2.9)
                    sunk += 1
        # Low ground on the plateau's back (frame) side, under its cliff, goes under too:
        # nothing walks there that does not belong to the plateau or the lanes before it.
        for j in range(cols.side):
            for i in range(cols.side):
                c = cols.at(i, j)
                if not c or c[0] != GROUND or c[1] >= level or (i, j) in plateau:
                    continue
                x, z = cols.centre(i, j)
                if x < p1['x'] + 10 and min(math.hypot(x - a, z - b) for a, b in cells) <= 62:
                    for px, pz in ((x, z), (mx - x, mz - z)):
                        self.c.call('map_blocks', map=M, op='cells', kind='deep',
                                    points=[[round(px, 2), round(pz, 2)]], radius=2.9)
                    sunk += 1
        problems = self.c.call('problems')['problems']
        if problems:
            raise RuntimeError(f'moat: {problems}')
        print('moat:', n, 'columns turned to water round each main base,', sunk, 'stray columns sunk')

    def clear_bases(self):
        """Nothing dressed stands on a base's hall spot or its fruit (the scatter keeps out
        of starts, not expansions): such pieces go."""
        m = self.c.call('read_document', document=f'maps/showcase/{M}.utcm/map.json')['value']
        objs = self.objects()
        # Each fruit's middle: 32 cells straight out on its side, (24, 24) on a diagonal
        # (D167's fixed gap; north is z = 0).
        step = {'n': (0, -32), 's': (0, 32), 'e': (32, 0), 'w': (-32, 0),
                'ne': (24, -24), 'nw': (-24, -24), 'se': (24, 24), 'sw': (-24, 24)}
        spots = [(b['x'], b['z']) for b in m['bases']]
        spots += [(b['x'] + step[b['turn']][0], b['z'] + step[b['turn']][1]) for b in m['bases']]
        keep = [o for o in objs if all(math.hypot(o['x'] - x, o['z'] - z) > 17.0 for x, z in spots)]
        self.c.call('edit', label='Wood Grave Look: bases kept clear', commands=[
            {'op': 'set', 'document': SCENERY, 'pointer': '/objects', 'value': keep}])
        print('clear bases:', len(objs) - len(keep), 'pieces moved off hall spots')

    def thin_bands(self):
        """Thin bands of forest floor left standing in water (a cove beside a channel, an
        old shore stroke; Jiri: "this band that you left out, delete it"): every run of
        unwalkable forest-floor cells at most 8 cells across with water on both ends, along
        rows and along columns, goes under."""
        import grids
        _, side, _, paint = grids.read(os.path.join(PACKAGE, 'terrain', 'block-paint.grid'))
        cols = self.cols

        def kind(x, y):
            v = paint[y * side + x]
            if v:
                return v - 1
            c = cols.at(x // BLOCK, y // BLOCK)
            return c[0] if c else None

        water = (SHALLOW, DEEP)
        runs = []
        for axis in (0, 1):
            for a in range(side):
                b = 0
                while b < side:
                    x, y = (b, a) if axis == 0 else (a, b)
                    if kind(x, y) == WALL:
                        start = b
                        while b < side and kind(*((b, a) if axis == 0 else (a, b))) == WALL:
                            b += 1
                        if b - start <= 8 and start > 0 and b < side:
                            before = kind(*((start - 1, a) if axis == 0 else (a, start - 1)))
                            after = kind(*((b, a) if axis == 0 else (a, b)))
                            if before in water and after in water:
                                p0 = (start, a) if axis == 0 else (a, start)
                                p1 = (b - 1, a) if axis == 0 else (a, b - 1)
                                runs.append((p0, p1))
                    b += 1
        for (x0, y0), (x1, y1) in runs:
            self.c.call('map_blocks', map=M, op='cells', kind='deep',
                        points=[[x0 - HALO + 0.5, y0 - HALO + 0.5], [x1 - HALO + 0.5, y1 - HALO + 0.5]], radius=1.2)
        problems = self.c.call('problems')['problems']
        if problems:
            raise RuntimeError(f'thin bands: {problems}')
        print('thin bands:', len(runs), 'runs sunk')

    def boulders(self):
        """Boulders here and there (Jiri: "add some boulders randomly"; Starcraft's maps
        keep rock clusters at cliff feet and lane edges): one to three boulders a few
        metres off cliff feet and tops, about every 70 m, mirrored; any the map check
        refuses is dropped."""
        objs = [o for o in self.objects() if not o.get('id', '').startswith('look-boulder-')]
        guard = self.protected()
        mx, mz = self.mirror()
        tops, feet = self.rim_chains()
        spots = []
        for chains_, push in ((feet, 3.0), (tops, -3.0)):
            for chain in chains_:
                for x, z in chain[::3]:
                    if (x + z) > (mx + mz) / 2 or any(math.hypot(x - a, z - b) < r + 4 for a, b, r in guard):
                        continue
                    if all(math.hypot(x - a, z - b) >= 70 for a, b in spots):
                        spots.append((x, z))
        placed = []
        for k, (x, z) in enumerate(spots):
            if smooth(x, z, 40.0, 77) < 0.35:
                continue
            n = 1 + int(3 * smooth(x, z, 13.0, 78)) % 3
            for i in range(n):
                a = (k * 2.1 + i * 2.4)
                dx, dz = math.cos(a) * 2.6 * i, math.sin(a) * 2.6 * i
                piece = ('boulder-' + 'abcd'[(k + i) % 4]) if i == 0 else ('stone-' + 'abcdef'[(k + i) % 6])
                for side, (px, pz) in enumerate(((x + dx, z + dz), (mx - x - dx, mz - z - dz))):
                    placed.append({'id': f'look-boulder-{k}-{i}-{side}', 'asset': f'scenery.wood-grave-rock-{piece}',
                                   'x': round(px, 2), 'z': round(pz, 2), 'elevation': 0,
                                   'yaw': round((a + side * math.pi) % math.tau, 3),
                                   'scale': round((1.6 if i == 0 else 1.1) + 0.5 * smooth(px, pz, 7.0, 79), 2),
                                   'heightMode': 'terrain', 'visible': True, 'locked': False})
        kept = self.keep_playable(objs, placed, 'Wood Grave Look: boulders')
        print('boulders:', len(kept), 'of', len(placed))

    def ramp_ferns(self):
        """Big ferns flanking each main base's way out (Jiri: "some fern close to the
        entrance of the base"): at the foot of the ramp that leaves the plateau, either side."""
        cols = self.cols
        m = self.c.call('read_document', document=f'maps/showcase/{M}.utcm/map.json')['value']
        p1 = mains(m)[0]
        mx, mz = self.mirror()
        ramps = [(i, j) for j in range(cols.side) for i in range(cols.side)
                 if (cols.at(i, j) or (9, 0))[0] == RAMP and math.hypot(cols.centre(i, j)[0] - p1['x'], cols.centre(i, j)[1] - p1['z']) < 110]
        objs = [o for o in self.objects() if not o.get('id', '').startswith('look-ramp-fern-')]
        if not ramps:
            print('ramp ferns: no ramp near the main base')
            return
        rx = sum(cols.centre(*q)[0] for q in ramps) / len(ramps)
        rz = sum(cols.centre(*q)[1] for q in ramps) / len(ramps)
        ux, uz = rx - p1['x'], rz - p1['z']
        d = math.hypot(ux, uz) or 1
        ux, uz = ux / d, uz / d
        px_, pz_ = -uz, ux
        spots = [(rx + ux * 14 + px_ * s, rz + uz * 14 + pz_ * s) for s in (-16, -21, 17, 22)]
        pieces = ('scenery.giants-fern-crown', 'scenery.wood-grave-fern-crown', 'scenery.giants-bracken', 'scenery.wood-grave-fern-upright')
        placed = []
        for k, (x, z) in enumerate(spots):
            for side, (qx, qz) in enumerate(((x, z), (mx - x, mz - z))):
                placed.append({'id': f'look-ramp-fern-{k}-{side}', 'asset': pieces[k], 'x': round(qx, 2), 'z': round(qz, 2),
                               'elevation': 0, 'yaw': round((k * 1.9 + side * math.pi) % math.tau, 3),
                               'scale': 0.55 if pieces[k].startswith('scenery.giants') else 1.6,
                               'heightMode': 'terrain', 'visible': True, 'locked': False})
        kept = self.keep_playable(objs, placed, 'Wood Grave Look: ferns at the base ramps')
        print('ramp ferns:', len(kept), 'of', len(placed))

    def hills(self):
        """The forest floor outside play rolls in low hills instead of lying flat (Jiri:
        "maybe some hills, so it doesn't look so artificial"): broad raised strokes over the
        frame, well clear of play's edge, mirrored. The ground's shape (D122) never changes
        a level, so nothing in play moves."""
        cols = self.cols
        dist = cols.distance(cols.frame)
        mx, mz = self.mirror()
        made = 0
        step = 36.0
        z = -HALO + step / 2
        while z < cols.size + HALO:
            x = -HALO + step / 2
            while x < cols.size + HALO:
                i, j = cols.column(x, z)
                if cols.frame(i, j) and dist[j * cols.side + i] * BLOCK >= 30 and z < mz / 2 + 0.5 * (x - mx / 2):
                    h = smooth(x, z, 70.0, 211)
                    if h > 0.45:
                        amount = round(150 + 450 * (h - 0.45) / 0.55)
                        for px, pz in ((x, z), (mx - x, mz - z)):
                            self.c.call('map_shape', map=M, op='raise', points=[[round(px, 2), round(pz, 2)]],
                                        radius=6, falloff=0.8, amount=amount)
                        made += 1
                x += step
            z += step
        print('hills:', made, 'raised (each mirrored)')

    def details(self):
        """Ground details (the Detail brush, D133; the `wood-grave` set): soft stains, a few
        pebbles and stray litter over the lanes, and humus, moss, pebbles and litter along
        every cliff foot and shore. Flat on the ground: texture, never clutter."""
        lo, hi = -HALO, self.cols.size + HALO
        path, row, z = [], 0, lo
        while z <= hi:
            xs = (lo, hi) if row % 2 == 0 else (hi, lo)
            path += [[xs[0], z], [xs[1], z]]
            z += 20
            row += 1
        self.c.call('map_details', map=M, op='erase', points=path, radius=12)
        cols = self.cols
        laid = 0

        def lay(pick, points, radius, density, **kw):
            nonlocal laid
            self.seed += 1
            try:
                r = self.c.call('map_details', map=M, op='scatter', pick=pick,
                                points=[[round(x, 2), round(z, 2)] for x, z in points],
                                radius=radius, density=density, **kw)
                laid += r.get('laid', 0) if isinstance(r, dict) else 0
            except RuntimeError as e:
                if 'nothing' not in str(e).lower():
                    raise
        # The lanes: runs of open ground row by row.
        step = 5
        for j in range(0, cols.side, step):
            run = []
            for i in range(cols.side + 1):
                if i < cols.side and cols.open(i, j):
                    run.append(cols.centre(i, j))
                    continue
                if len(run) >= 3:
                    lay('Stains', run, 12, 0.16)
                    lay('Litter', run, 8, 0.01)
                    for x, z in run[::6]:
                        lay('Pebbles', [(x, z)], 2, 0.12)
                run = []
        # The edges: cliff feet and shores.
        _, feet = self.rim_chains()
        for chain in feet + self.shore_chains():
            lay('humus-long', chain, 3, 0.25, turn=15)
            lay('Moss', chain, 2.5, 0.35)
            lay('Pebbles', chain, 2, 0.12)
            lay('Litter', chain, 2.5, 0.05)
        print('details:', laid, 'laid')

    def shore_chains(self):
        cols = self.cols
        shore = cols.edges(lambda a, b: cols.water(*a) and cols.at(*b) is not None and not cols.water(*b))
        return chains(thin([cols.centre(i, j) for i, j in shore], 6.0), 14.0)

    def banks(self):
        self.erase('scatter.bank')
        cols = self.cols
        # Every bank: play's and the frame's.
        land = cols.edges(lambda a, b: (cols.open(*a) or cols.frame(*a)) and cols.water(*b))
        laid = 0
        for chain in chains(thin([cols.centre(i, j) for i, j in land], 6.0), 14.0):
            # The frame's banks fuller: its edge with the water is a straight line otherwise.
            frame = cols.frame(*cols.column(*chain[0]))
            laid += self.scatter('scatter.bank', chain, radius=6, density=0.55 if frame else 0.3, mode='bank', reach=4 if frame else 3)
            laid += self.scatter('scatter.rim-stones', chain, radius=6, density=0.5, mode='bank', reach=2, scale=[1.2, 2.2])
        print('banks laid', laid)

    def water(self):
        for s in ('scatter.lily-pads', 'scatter.floating-leaves'):
            self.erase(s)
        laid = {'pads': 0, 'leaves': 0}
        for chain in self.shore_chains():
            laid['pads'] += self.scatter('scatter.lily-pads', chain, radius=8, density=0.1, scale=[1.6, 3.2])
            laid['leaves'] += self.scatter('scatter.floating-leaves', chain, radius=10, density=0.012, scale=[1.0, 1.8])
        print('water', laid)

    def components(self):
        """Connected open ground of one level: (level, columns)."""
        cols, n = self.cols, self.cols.side
        seen, out = set(), []
        for j in range(n):
            for i in range(n):
                if (i, j) in seen or not cols.open(i, j):
                    continue
                level = cols.at(i, j)[1]
                stack, comp = [(i, j)], []
                seen.add((i, j))
                while stack:
                    a, b = stack.pop()
                    comp.append((a, b))
                    for da, db in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                        q = (a + da, b + db)
                        if q not in seen and cols.open(*q) and cols.at(*q)[1] == level:
                            seen.add(q)
                            stack.append(q)
                out.append((level, comp))
        return out

    def avoid(self):
        """What a pocket keeps away from: the starts, the mines and the camps' places."""
        m = json.load(open(os.path.join(PACKAGE, 'map.json')))
        pts = [(s['x'], s['z'], 48.0) for s in mains(m)]
        pts += [(e['position']['x'], e['position']['y'], 14.0) for e in m['entities']]
        return pts

    def groves(self):
        """The target's pockets (its groves picture): a stump on every round island, and
        mushroom groves with clover, saplings and the odd log tucked against cliff feet."""
        for s in ('scatter.mushroom-grove',):
            self.erase(s)
        placed = []
        # Round islands: an overgrown stump filling each.
        for level, comp in self.components():
            if level >= 2 and 12 <= len(comp) <= 30:
                xs = [self.cols.centre(*p) for p in comp]
                cx, cz = sum(p[0] for p in xs) / len(xs), sum(p[1] for p in xs) / len(xs)
                diameter = 2 * math.sqrt(len(comp) * BLOCK * BLOCK / math.pi)
                placed.append({'id': f'look-grove-stump-{len(placed)}', 'asset': 'scenery.wood-grave-stump',
                               'x': round(cx, 2), 'z': round(cz, 2), 'elevation': 0,
                               'yaw': round((cx * 0.37 + cz * 0.11) % 6.28, 3),
                               'scale': round(min(1.0, diameter / 26.0), 3), 'heightMode': 'terrain',
                               'visible': True, 'locked': False})
        # The islands' own growth: the play area's lanes stay clean (Jiri: a great division
        # between what is walkable and what is not), so pockets live where nothing walks.
        laid = 0
        for level, comp in self.components():
            if level >= 2 and 12 <= len(comp) <= 30:
                xs = [self.cols.centre(*p) for p in comp]
                cx, cz = sum(p[0] for p in xs) / len(xs), sum(p[1] for p in xs) / len(xs)
                r = math.sqrt(len(comp) * BLOCK * BLOCK / math.pi)
                laid += self.scatter('scatter.mushroom-grove', [(cx, cz)], radius=r + 2, density=0.7, scale=[0.7, 1.3])
                laid += self.scatter('scatter.edge-trees', [(cx, cz)], radius=r + 2, density=0.35, scale=[0.7, 1.1])
        # Read after the brush has laid, so the hand placements join what it laid.
        objs = [o for o in self.objects() if not o.get('id', '').startswith('look-grove-')]
        kept = self.keep_playable(objs, placed, 'Wood Grave Look: groves')
        print('groves:', laid, 'pieces on islands,', len(kept), 'placed,', len(placed) - len(kept), 'dropped')

    def keep_playable(self, objs, placed, label):
        """Adds the placements one by one, dropping any the map check refuses (one that
        closes a way between starts)."""
        kept = []
        for o in placed:
            self.c.call('edit', label=label, commands=[
                {'op': 'set', 'document': SCENERY, 'pointer': '/objects', 'value': objs + kept + [o]}])
            if self.c.call('problems')['problems']:
                continue
            kept.append(o)
        self.c.call('edit', label=label, commands=[
            {'op': 'set', 'document': SCENERY, 'pointer': '/objects', 'value': objs + kept}])
        return kept


    # Frame scatter a patch takes the place of (its own pieces grow there instead).
    PATCH_CLEARS = ('scatter.forest-floor', 'scatter.forest-giants', 'scatter.big-ferns', 'scatter.edge-trees')

    def patch_spots(self):
        """Where the forest floor gets procedural patches (D169), on player 1's half (each
        mirrors): groves of `patch.forest-grove` deep enough on the frame to reach their
        big core, and smaller groves and leaf litter close along play's edge, where the
        camera sees them; none in the strip between play and the camera."""
        cols = self.cols
        dist = cols.distance(cols.frame)
        mx, mz = self.mirror()
        bottom = cols.playable['z'] + cols.playable['height']
        spots = []
        for radius, near, far, gap in ((34, 0, 40, 110), (20, 0, 24, 64), (13, 0, 14, 44)):
            for x, z, r in self.frame_dabs(radii=(radius,)):
                i, j = cols.column(x, z)
                d = dist[j * cols.side + i] * BLOCK - 2.0 - r
                if not (near <= d <= far) or z > bottom - 12 or z < mz / 2:
                    continue
                if all(math.hypot(x - a, z - b) >= max(gap, ra + r + 10) for a, b, ra in spots):
                    spots.append((x, z, r))
        return spots

    def patches(self):
        """Lush patches of forest floor on the frame (D169's Patch tool, one object each),
        mirrored; the frame scatter they cover goes first so the patch grows in its place."""
        for p in self.c.call('map_patch', map=M, op='list')['patches']:
            self.c.call('map_patch', map=M, op='delete', id=p['id'])
        mx, mz = self.mirror()
        spots = self.patch_spots()
        spots += [(mx - x, mz - z, r) for x, z, r in spots]
        clears = set()
        for set_ in self.PATCH_CLEARS:
            for piece in json.load(open(os.path.join(ROOT, 'base', 'landscape', 'scatter', set_.split('.')[1] + '.json')))['pieces']:
                clears.add(piece['scenery'])
        objs = self.objects()
        kept = [o for o in objs if o.get('patch') or o['asset'] not in clears or
                all(math.hypot(o['x'] - x, o['z'] - z) > r for x, z, r in spots)]
        self.c.call('edit', label='Wood Grave Look: room for the patches', commands=[
            {'op': 'set', 'document': SCENERY, 'pointer': '/objects', 'value': kept}])
        made = 0
        for k, (x, z, r) in enumerate(spots):
            half = k % (len(spots) // 2)
            recipe = 'patch.leaf-litter' if r < 30 and half % 3 == 2 else 'patch.forest-grove'
            # A short wandering stroke, not a disc: the blob reads as grown, not stamped.
            a = (x * 0.13 + z * 0.07) % math.tau
            pts = [(x - 0.45 * r * math.cos(a), z - 0.45 * r * math.sin(a)), (x, z),
                   (x + 0.4 * r * math.cos(a + 0.6), z + 0.4 * r * math.sin(a + 0.6))]
            p = self.c.call('map_patch', map=M, op='create', recipe=recipe, density=1.0, seed=100 + half,
                            points=[[round(px, 2), round(pz, 2)] for px, pz in pts], radius=round(r * 0.72, 1))
            made += 1
        # A grove on each island, and a light sprinkle at cliff feet in play (Jiri: "a
        # tiny sprinkle … shroom here and there, some fern"): small patches that never
        # reach past their light edge band; one the map check refuses goes again.
        for x, z in ISLANDS:
            for cx, cz in ((x, z), (mx - x, mz - z)):
                self.c.call('map_patch', map=M, op='create', recipe='patch.forest-grove', density=1.3,
                            seed=300, points=[[cx, cz]], radius=ISLAND_RADIUS - 3)
                made += 1
        guard = self.protected()
        tops, feet = self.rim_chains()
        cols = self.cols
        # Crevices: cliff-foot points with cliff on most sides (a pocket in the cliff line),
        # where Starcraft's maps tuck their densest growth; groves there, a bit fuller.
        def walled(x, z):
            here = cols.at(*cols.column(x, z))
            if not here:
                return 0.0
            n = hits = 0
            for k in range(16):
                a = k / 16 * math.tau
                c = cols.at(*cols.column(x + math.cos(a) * 12, z + math.sin(a) * 12))
                n += 1
                hits += bool(c and (c[1] > here[1] or c[0] in (WALL,)))
            return hits / n
        crevices = []
        for chain in feet:
            for x, z in chain:
                if z < mz / 2 + 0.5 * (x - mx / 2) and walled(x, z) >= 0.5 and \
                        all(math.hypot(x - a, z - b) > rr + 8 for a, b, rr in guard) and \
                        all(math.hypot(x - a, z - b) > 60 for a, b in crevices):
                    crevices.append((x, z))
        tucked = 0
        for k, (x, z) in enumerate(crevices):
            ids = [self.c.call('map_patch', map=M, op='create', recipe='patch.forest-grove', density=1.0,
                               seed=500 + k, points=[[round(cx, 2), round(cz, 2)]], radius=10)['id']
                   for cx, cz in ((x, z), (mx - x, mz - z))]
            if self.c.call('problems')['problems']:
                for i in ids:
                    self.c.call('map_patch', map=M, op='delete', id=i)
            else:
                tucked += 2
        # Clusters along cliff tops, as Starcraft lines its rims with trees.
        rimmed = 0
        rim_spots = []
        for chain in tops:
            for x, z in chain:
                if z < mz / 2 + 0.5 * (x - mx / 2) and all(math.hypot(x - a, z - b) > rr + 8 for a, b, rr in guard) \
                        and all(math.hypot(x - a, z - b) > 75 for a, b in rim_spots + crevices):
                    rim_spots.append((x, z))
        for k, (x, z) in enumerate(rim_spots):
            ids = [self.c.call('map_patch', map=M, op='create', recipe='patch.forest-grove', density=0.8,
                               seed=600 + k, points=[[round(cx, 2), round(cz, 2)]], radius=7)['id']
                   for cx, cz in ((x, z), (mx - x, mz - z))]
            if self.c.call('problems')['problems']:
                for i in ids:
                    self.c.call('map_patch', map=M, op='delete', id=i)
            else:
                rimmed += 2
        print('patches:', tucked, 'in crevices,', rimmed, 'along cliff tops')
        spots = []
        for chain in feet:
            for x, z in chain:
                if z < mz / 2 + 0.5 * (x - mx / 2) and all(math.hypot(x - a, z - b) > rr + 6 for a, b, rr in guard) \
                        and all(math.hypot(x - a, z - b) > 55 for a, b in spots):
                    spots.append((x, z))
        sprinkled = 0
        for k, (x, z) in enumerate(spots):
            ids = []
            for cx, cz in ((x, z), (mx - x, mz - z)):
                p = self.c.call('map_patch', map=M, op='create', recipe='patch.forest-grove', density=0.5,
                                seed=400 + k, points=[[round(cx, 2), round(cz, 2)]], radius=7)
                ids.append(p.get('id') or p.get('patch', {}).get('id'))
            if self.c.call('problems')['problems']:
                for i in ids:
                    if i:
                        self.c.call('map_patch', map=M, op='delete', id=i)
            else:
                sprinkled += 2
        print('patches:', made, 'made,', sprinkled, 'cliff-foot sprinkles,', len(objs) - len(kept), 'frame pieces cleared')


PHASES = ['landmarks', 'shoreline', 'frame_level', 'bends', 'hills', 'moat', 'thin_bands', 'islands', 'bases', 'wells', 'camps', 'frame', 'giants', 'edge', 'rims', 'banks', 'water', 'groves', 'features', 'details', 'clear_bases', 'patches', 'base_ferns', 'boulders', 'ramp_ferns']


def shot(argv):
    import argparse
    p = argparse.ArgumentParser()
    p.add_argument('--out', default=os.path.join(ROOT, 'target', 'shots', 'wood-grave-look.png'))
    p.add_argument('extra', nargs='*')
    a = p.parse_args(argv)
    os.makedirs(os.path.dirname(a.out), exist_ok=True)
    cmd = [os.path.join(ROOT, 'target', 'release', 'canopy'), 'shot', '--data', ROOT, '--map', M,
           '--camera', VIEW['camera'], '--pitch', VIEW['pitch'], '--hour', VIEW['hour'],
           '--size', VIEW['size'], '--out', a.out] + a.extra
    subprocess.run(cmd, cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
    print(a.out)


if __name__ == '__main__':
    args = sys.argv[1:]
    if args[:1] == ['shot']:
        shot(args[1:])
        sys.exit()
    save = '--no-save' not in args
    phases = [a for a in args if not a.startswith('--')] or PHASES
    d = Dresser()
    for ph in phases:
        getattr(d, ph)()
    problems = d.c.call('problems')
    print(problems)
    if save:
        print(d.c.call('save', force=False))
