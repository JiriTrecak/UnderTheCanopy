"""The Substance Well's pool effect, in the authoring nodes (D115; skill
canopy-effect-design): substance turning in the pool and seeping out of the roots around
it. Played always at the deposit model's `socket_pool` (the pool's surface).

Jiri picked it from three takes (2026-11-12): the whirl's surface (two counter-turning
swirls, motes drawn round and in, a thread rising from the heart, glints) with the seep's
wisps breathing off the roots' feet.

    python3 -I tools/effects/substance_well.py base

writes `base/effects/buildings/substance-well-pool.json`. `SCALE` is the deposit's
`modelScale` (the pool's size follows the model); the substance's colour is `SUBSTANCE`
(blue today; it may turn violet: change it here).
"""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from showcase import TWINKLE, at, board, colour, ground, layer, life, size, spin, stream  # noqa: E402

SCALE = 2.0
POOL = 1.6 * SCALE  # the pool's radius, m
ROOTS = 2.9 * SCALE  # the roots' feet around it, m

# Linear RGBA ramps: pale enough to read over the pool's own bright blue (additive blue on
# blue vanishes), cooling to a deep tail.
SUBSTANCE = [(0, [0, 0, 0, 0]), (0.18, [0.95, 1.25, 1.9, 1]), (0.55, [0.35, 0.6, 1.4, 0.8]), (1, [0.06, 0.1, 0.5, 0])]
SUBSTANCE_FAST = [(0, [0, 0, 0, 0]), (0.08, [1.8, 2.0, 2.4, 1]), (0.35, [0.5, 0.75, 1.6, 0.8]), (1, [0.06, 0.1, 0.45, 0])]
# A held surface layer: fades in, holds, fades out, so overlapping copies crossfade.
HOLD = [(0, [0, 0, 0, 0]), (0.25, [0.7, 0.95, 1.6, 1]), (0.75, [0.7, 0.95, 1.6, 1]), (1, [0, 0, 0, 0])]
FLAT = [(0, 1.0), (1, 1.0)]


def pool():
    s = SCALE
    return {'id': 'effect.buildings.substance-well-pool', 'name': 'Substance Well pool', 'durationTicks': 160,
            'loop': True, 'description': 'Substance turning in the pool and seeping from its roots.'}, [
        layer('swirl', 'Swirl', stream(0.6), life(4.0, 5.0), at(0.06), size(FLAT, 2.05 * POOL, 2.25 * POOL),
              colour(HOLD, 0.9, 1.1, (0, 0.15, 0.9)), spin(0, 360, 34, 46), ground('swirl', 0.3)),
        layer('counter', 'Counter swirl', stream(0.6), life(4.0, 5.0), at(0.1), size(FLAT, 1.4 * POOL, 1.55 * POOL),
              colour(HOLD, 0.8, 1.0, (0, 0.2, 1.0)), spin(0, 360, -80, -60), ground('swirl-blur', 0.3)),
        layer('drawn', 'Drawn-in motes', stream(40), life(2.2, 3.2),
              ('shape', {'shape': 'ring', 'radius': POOL, 'height': 0.1, 'offset': [0, 0.15, 0]}),
              ('launch', {'direction': 'outward', 'speed': [-0.9 * s, -0.6 * s]}),
              ('physics', {'gravity': [0, 0.9, 0], 'drag': 0.3}), ('orbit', {'speed': [150, 240]}),
              size(TWINKLE, 0.25, 0.6), colour(SUBSTANCE, 1.5, 5.0, (0, 0.2, 1.6)), board('pin-dot')),
        layer('thread', 'Rising thread', stream(9), life(1.4, 2.0), at(0.2, 'disc', radius=0.25 * s),
              ('launch', {'direction': 'up', 'speed': [1.8, 3.0]}), ('physics', {'drag': 0.25}),
              ('orbit', {'speed': [60, 140]}),
              size([(0, 0.0), (0.2, 1.0), (1, 0.0)], 0.45, 0.9, stretch=0.35), colour(SUBSTANCE, 1.2, 2.5, (0, 0.2, 1.6)),
              board('soft-beam-thin', facing='velocity')),
        layer('heart', 'Heart glow', stream(0.8), life(2.5, 3.0), at(0.25),
              size([(0, 0.8), (0.5, 1.0), (1, 0.8)], 1.3 * s, 1.7 * s),
              colour(HOLD, 0.8, 1.1, (0, 0.2, 1.0)), board('soft-dot-wide')),
        layer('glints', 'Glints', stream(9), life(0.8, 1.4), at(0.12, 'disc', radius=POOL),
              size(TWINKLE, 0.3, 0.9), colour(SUBSTANCE_FAST, 1.0, 5.0, (0, 0.2, 2.0)), spin(), board('star-glint')),
        layer('wisps', 'Root wisps', stream(28), life(1.8, 2.8),
              ('shape', {'shape': 'cylinder', 'radius': ROOTS, 'inner': 0.75, 'height': 1.2 * s, 'offset': [0, -0.4 * s, 0]}),
              ('launch', {'direction': 'up', 'speed': [0.5, 1.2]}), ('physics', {'gravity': [0, 0.6, 0], 'drag': 0.35}),
              ('turbulence', {'strength': 1.2, 'scale': 1.6 * s, 'speed': 0.5}),
              size([(0, 0.3), (0.3, 1.0), (1, 1.8)], 0.7 * s, 1.3 * s), colour(SUBSTANCE, 0.35, 0.7, (0, 0.2, 0.6)), spin(),
              board('soft-dot-wide', soft=0.5)),
    ]


def main():
    package = sys.argv[1]
    doc, layers = pool()
    doc = dict({k: v for k, v in doc.items() if k != 'graphs'}, layers=layers)
    path = os.path.join(package, 'effects', 'buildings', 'substance-well-pool.json')
    with open(path, 'w') as f:
        json.dump(doc, f, indent=2)
        f.write('\n')
    print('wrote', path, len(layers), 'layers')


if __name__ == '__main__':
    main()
