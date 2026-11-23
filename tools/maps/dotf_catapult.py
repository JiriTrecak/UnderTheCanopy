"""Defense of the Forest's lane catapult: its effects (D113/D115 authoring nodes, the flight in
the missile layers projectiles still use), written into the map package:

    python3 tools/maps/dotf_catapult.py

- `effect.lanes.catapult.launch`: the throw, at the bucket on the attack clip's `release`: a
  puff of bark dust and a spray of leaves and chips flung after the shot;
- `effect.lanes.catapult.shot` (the projectile): the hazelnut (geometry 2 of the catapult's
  asset) on its arc;
- `effect.lanes.catapult.trail` (the launch effect, lasting the flight): a faint wake of dust
  and a few falling chips riding the same arc;
- `effect.lanes.catapult.impact`: a heavy thud where the nut lands: a short warm flash and
  light, a dust ring rolling out, splinters and nut-shell chunks thrown up, the ground darkened;
- `effect.lanes.catapult.wreck`: the machine breaking up on the death clip's `break`.

Dust is tan, never grey; nothing glows but the impact's instant. The debris atlas is
`asset.effects.lanes.catapult-debris` (a twig splinter, a wood chunk, a bark chip, an oak leaf).
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(ROOT, 'tools', 'effects'))
from showcase import burst, life, at, size, colour, spin  # noqa: E402
from dotf_spells_2 import (L, flash, ring, shadow, dust, light, launch, physics, board,  # noqa: E402
                           Z, CHUNK, CHUNKS, SMOKE_FLIP)

PACKAGE = os.path.join(ROOT, 'base', 'maps', 'skirmish', 'defense-of-the-forest.utcm')
DEBRIS = 'asset.effects.lanes.catapult-debris'
MODEL = 'asset.models.units.lanes-catapult'
FLIGHT = 36   # the shell's flight ticks (unit.lanes.catapult)
ARC = 3.2     # the lob's height at its middle, world units

# Natural colours (the atlas is painted). Particles are unlit, so matter is kept well under 1
# or it glows like embers against the lit wood at night.
WOOD = [(0, [0.5, 0.48, 0.46, 1]), (0.8, [0.46, 0.44, 0.42, 1]), (1, [0.42, 0.4, 0.38, 0])]
SHELL = [(0, [0.3, 0.14, 0.07, 1]), (0.8, [0.26, 0.12, 0.06, 1]), (1, [0.22, 0.1, 0.05, 0])]
BARK_DUST = [(0, [0.34, 0.29, 0.22, 0]), (0.12, [0.32, 0.27, 0.21, 0.55]), (1, [0.22, 0.19, 0.15, 0])]
THUD = [(0, Z), (0.08, [2.4, 1.9, 1.3, 1]), (0.35, [1.2, 0.7, 0.35, 0.7]), (1, [0.3, 0.12, 0.04, 0])]
RING_DUST = [(0, [0.38, 0.33, 0.26, 0]), (0.1, [0.36, 0.31, 0.25, 0.7]), (1, [0.27, 0.23, 0.18, 0])]


def chips(id, n, lo, hi, y=0.5, radius=0.5, secs=(0.8, 1.4), w=(0.35, 0.6), angle=55, gravity=-24.0,
          grad=WOOD, t=0.0, bounce=True, drag=0.3, **f):
    """Splinters, bark chips and leaves from the atlas, thrown up and out, tumbling, falling."""
    chain = [burst(n, t), life(*secs), at(y, 'sphere', radius=radius, fill='surface'),
             launch('cone', lo, hi, angle=angle), physics(gravity, drag)]
    if bounce:
        chain.append(('bounce', {'restitution': 0.25, 'friction': 0.7}))
    chain += [size([(0, 1.0), (1, 0.85)], w[0], w[1]), colour(grad), spin(0, 360, -700, 700), CHUNKS,
              board(DEBRIS, blend='alpha')]
    return L(id, 'Chips', *chain, **f)


def leaves(id, n, lo, hi, y=0.5, radius=0.4, secs=(1.2, 2.0), w=(0.3, 0.45), t=0.0, **f):
    """A few light bits that float down slowly, swaying (drag and turbulence)."""
    return L(id, 'Leaves', burst(n, t), life(*secs), at(y, 'sphere', radius=radius, fill='surface'),
             launch('cone', lo, hi, angle=70), physics(-3.5, 2.2),
             ('turbulence', {'strength': 2.0, 'scale': 1.5, 'speed': 1.0}),
             size([(0, 1.0), (1, 0.9)], w[0], w[1]), colour(WOOD), spin(0, 360, -260, 260), CHUNKS,
             board(DEBRIS, blend='alpha'), **f)


def puff(id, n, radius, lo, hi, y, secs=(0.6, 1.1), w=(1.2, 2.6), grad=BARK_DUST, t=0.0, **f):
    """Bark dust: a few soft flipbook puffs pushed out and hanging."""
    return L(id, 'Dust puff', burst(n, t), life(*secs), at(y, 'sphere', radius=radius, fill='volume'),
             launch('outward', lo, hi), physics(0.6, 2.8), size([(0, w[0]), (1, w[1])]),
             spin(0, 360, -50, 50), SMOKE_FLIP, colour(grad), board('fire-smoke', blend='alpha', soft=1.0), **f)


EFFECTS = {}


def effect(name, title, description, duration, graphs=(), legacy=()):
    eid = 'effect.lanes.catapult.' + name
    EFFECTS[eid] = ('effects/units/catapult/%s.json' % name,
                    {'id': eid, 'name': title, 'description': description, 'durationTicks': duration,
                     'loop': False, 'layers': list(legacy), 'graphs': list(graphs)})


# --- The throw.
effect('launch', 'Catapult launch', 'The arm whips over: bark dust puffs from the bucket and leaves and chips fly after the shot.', 60, graphs=[
    puff('dust', 6, 0.35, 1.5, 3.5, 0.0, w=(0.9, 2.2)),
    chips('chips', 7, 3.0, 6.0, y=0.0, radius=0.3, secs=(0.7, 1.2), w=(0.25, 0.42), angle=60),
    leaves('leaves', 5, 1.5, 3.5, y=0.0, radius=0.3),
])

# --- The shot in flight.
effect('shot', 'Catapult shot', 'The hazelnut on its lob (geometry 2 of the catapult asset).', FLIGHT, legacy=[{
    'id': 'nut', 'enabled': True, 'shape': 'missile', 'colour': '#ffffff', 'accent': '#ffffff',
    'durationTicks': FLIGHT, 'count': 1, 'size': 1.15, 'height': 0, 'arcHeight': ARC,
    'model': {'asset': MODEL, 'role': 'geometry', 'index': 2, 'rotation': {'x': 0, 'y': 0, 'z': 0}},
}])


def riding(id, colour_hex, accent, count, size_, rate, life_ticks, start, end, blend, texture, opacity, gravity=0.0,
           drag=1.5, flip=None, cone=180, speed=0.3):
    lay = {'id': id, 'enabled': True, 'shape': 'particles', 'colour': colour_hex, 'accent': accent,
           'durationTicks': FLIGHT, 'count': count, 'size': size_, 'height': 0, 'rides': 'tracer', 'blend': blend,
           'texture': {'asset': texture, 'role': 'image', 'index': 1},
           'emitter': {'mode': 'continuous', 'lifetimeTicks': life_ticks, 'rate': rate, 'speed': speed,
                       'speedVariation': 0.6, 'direction': {'x': 0, 'y': 1, 'z': 0}, 'coneDegrees': cone,
                       'gravity': gravity, 'drag': drag, 'spawnRadius': 0.12, 'startSize': start, 'endSize': end,
                       'spin': 0, 'fadeIn': 0.0, 'fadeOut': 0.5, 'space': 'world', 'inheritVelocity': 0.05,
                       'opacityOverLife': [{'at': 0, 'value': 0}, {'at': 0.1, 'value': opacity}, {'at': 1, 'value': 0}]}}
    if flip:
        lay['flipbook'] = flip
    return lay


effect('trail', 'Catapult trail', 'A faint wake of bark dust and a few falling chips behind the hazelnut.', FLIGHT, legacy=[
    {'id': 'tracer', 'enabled': True, 'shape': 'missile', 'colour': '#d8c4a0', 'accent': '#d8c4a0',
     'durationTicks': FLIGHT, 'count': 1, 'size': 0.05, 'height': 0, 'blend': 'normal', 'intensity': 0.0,
     'texture': {'asset': 'asset.effects.vfx.mote', 'role': 'image', 'index': 1}, 'arcHeight': ARC},
    riding('dust', '#5e5142', '#7a6c5a', 22, 0.5, 26, 22, 0.5, 1.4, 'normal', 'asset.effects.vfx.puff', 0.32,
           gravity=-0.2, flip={'columns': 2, 'rows': 2, 'firstFrame': 0, 'frames': 4, 'frameTicks': 400,
                               'mode': 'once', 'randomStart': True}),
    riding('chips', '#7a7470', '#7a7470', 6, 0.22, 7, 30, 0.22, 0.18, 'normal', DEBRIS, 0.9, gravity=-9.0,
           drag=0.4, flip={'columns': 2, 'rows': 2, 'firstFrame': 0, 'frames': 4, 'frameTicks': 400,
                           'mode': 'once', 'randomStart': True}, cone=120, speed=1.2),
])

# --- The thud. Shells land at the target's centre, so on a tower (the catapult's work) the
# ground-level burst is under the roof: the flash, light and splinters rise above it and the
# dust ring rolls out past the footprint.
effect('impact', 'Catapult impact', 'A heavy thud: a short warm flash, a dust ring rolling out, splinters and nut-shell chunks thrown high, darkened ground.', 72,
       graphs=[
           shadow('dent', 4.2, secs=1.8),
           flash('flash', THUD, 3.8, y=2.2, secs=0.18, boost=2.0),
           L('bloom', 'Warm bloom', burst(1), life(0.35), at(1.2), size([(0, 0.5), (0.2, 1.0), (1, 1.1)], 6.0, 6.0),
             colour(THUD, 0.35, 0.35), board('soft-dot-wide')),
           ring('shock', RING_DUST, 0.6, 4.6, secs=0.5, y=0.25, texture='ring-thick', boost=0.0),
           dust('dust', 14, 1.4, 5.0, 9.0, secs=(0.9, 1.5), w=(1.8, 4.2), grad=RING_DUST, y=0.35),
           puff('cloud', 6, 0.9, 1.0, 2.4, 1.6, secs=(0.8, 1.3), w=(1.6, 3.2)),
           chips('splinters', 14, 8.0, 13.0, y=1.2, radius=0.6, secs=(1.0, 1.6), w=(0.36, 0.6), angle=45, gravity=-26.0),
           L('shell', 'Shell chunks', burst(6), life(0.9, 1.4), at(1.0, 'sphere', radius=0.4, fill='surface'),
             launch('cone', 6.0, 10.0, angle=45), physics(-26, 0.3), ('bounce', {'restitution': 0.3, 'friction': 0.6}),
             size([(0, 1.0), (1, 0.85)], 0.3, 0.48), colour(SHELL), spin(0, 360, -800, 800), CHUNKS,
             board(CHUNK, blend='alpha')),
       ],
       legacy=[light('light', '#ffb468', 9.0, 2.5, 8.0, dur=8)])

# --- The wreck.
effect('wreck', 'Catapult wreck', 'The machine breaks up: a burst of splinters and bark, a cloud of dust, leaves drifting down.', 100, graphs=[
    puff('cloud', 9, 1.0, 1.0, 2.6, 0.2, secs=(1.0, 1.8), w=(1.8, 3.6)),
    dust('dust', 10, 1.0, 3.0, 5.5, secs=(1.0, 1.6), w=(1.6, 3.2), grad=RING_DUST, y=-0.6),
    chips('splinters', 18, 4.0, 8.0, y=0.0, radius=0.9, secs=(1.0, 1.7), w=(0.35, 0.65), angle=60),
    leaves('leaves', 8, 2.5, 4.5, y=0.2, radius=0.7, secs=(1.6, 2.6), w=(0.32, 0.5)),
])


def write(rel, doc):
    path = os.path.join(PACKAGE, rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'w') as f:
        json.dump(doc, f, indent=2, ensure_ascii=False)
        f.write('\n')


def main():
    for path, doc in EFFECTS.values():
        write(path, doc)
    print(len(EFFECTS), 'effects')


if __name__ == '__main__':
    main()
