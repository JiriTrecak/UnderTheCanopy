"""The Hollow Brood's effects (the first campaign mission, a night walk in the Enchanted
Forest): the falls' mist, the sick pool, the Hollow's breath, the shrine's moonbeam, the
lantern road's motes and cold wisps, and the scenes' one-shots (Ashka rising and falling, a
sentry collapsing). Written in the authoring nodes (D115) with the craft of skill
canopy-effect-design: substance glows violet to blue (never green), the road's lanterns amber,
the moon silver-blue.

    python3 -I tools/effects/hollow_brood.py

Rewrites base/effects/environment/{falls-mist,sick-pool,hollow-breath,moonbeam,lantern-motes,
dead-lantern-wisp}.json and base/effects/scenes/hollow-brood/*.json."""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import convert_layers  # noqa: E402  (beside this script; -I leaves it off the path)

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FX = 'asset.effects.fx.'
VFX = 'asset.effects.vfx.'


def keys(*pairs):
    return {'keys': [{'t': t, 'v': list(v) if isinstance(v, (list, tuple)) else [v]} for t, v in pairs]}


def layer(id, name, *chain, start=0):
    """A layer: `chain` is (kind, settings[, id]) in flow order, wired out -> in."""
    nodes, wires = [], []
    for i, step in enumerate(chain):
        kind, settings = step[0], step[1]
        if kind == 'life':
            nodes[0]['inputs']['life'] = settings
            continue
        nid = step[2] if len(step) > 2 else '%s%d' % (kind, i)
        nodes.append({'id': nid, 'kind': kind, 'at': [0.0, len(nodes) * 150.0], 'inputs': dict(settings)})
        if len(nodes) > 1:
            wires.append({'from': '%s.out' % nodes[-2]['id'], 'to': '%s.in' % nid})
    out = {'id': id, 'name': name, 'graph': {'nodes': nodes, 'wires': wires}}
    if start:
        out['startTick'] = start
    return out


# -- Node helpers ------------------------------------------------------------------------

def burst(count, time=0.0, **more):
    return ('spawner', dict({'mode': 'burst', 'count': count, 'time': time}, **more))


def stream(rate, duration=0.0, delay=0.0, curve=None, **more):
    s = dict({'mode': 'stream', 'rate': rate, 'duration': duration, 'delay': delay}, **more)
    if curve:
        s['rateCurve'] = keys(*curve)
    return ('spawner', s)


def event(source, name, spray=0.0, rate=0.0, curve=None):
    s = {'mode': 'event', 'layer': source, 'event': name}
    if spray:
        s.update({'spray': spray, 'rate': rate})
        if curve:
            s['rateCurve'] = keys(*curve)
    return ('spawner', s)


def life(lo, hi=None):
    return ('life', [lo, lo if hi is None else hi])


def shape(kind='point', y=0.0, **more):
    return ('shape', dict({'shape': kind, 'offset': [0.0, y, 0.0]}, **more))


def launch(direction, lo, hi, **more):
    return ('launch', dict({'direction': direction, 'speed': [lo, hi]}, **more))


def physics(gravity=0.0, drag=0.0, wind=None):
    p = {'gravity': [0.0, gravity, 0.0], 'drag': drag}
    if wind:
        p['wind'] = list(wind)
    return ('physics', p)


def turbulence(strength, scale, speed):
    return ('turbulence', {'strength': strength, 'scale': scale, 'speed': speed})


def orbit(lo, hi):
    return ('orbit', {'speed': [lo, hi]})


def size(curve, lo=1.0, hi=None, stretch=0.0):
    s = {'size': [lo, lo if hi is None else hi], 'curve': keys(*curve)}
    if stretch:
        s['stretch'] = stretch
    return ('sizeOverLife', s)


def colour(gradient, lo=1.0, hi=None, shift=(0.0, 0.0, 0.0), hue=0.0):
    c = {'gradient': keys(*gradient), 'brightness': [lo, lo if hi is None else hi], 'shift': list(shift)}
    if hue:
        c['hue'] = hue
    return ('colourOverLife', c)


def spin(lo=0.0, hi=360.0, slo=0.0, shi=0.0):
    return ('spin', {'angle': [lo, hi], 'speed': [slo, shi]})


def emit(id, when, **more):
    return ('emit', dict({'when': when}, **more), id)


def board(texture, **more):
    return ('billboard', dict({'texture': texture if texture.startswith('asset.') else FX + texture}, **more))


def ground(texture, soft=0.0):
    return board(texture, facing='ground', soft=soft)


SMOKE = ('flipbook', {'first': 18, 'last': 63})
SMOKE_EARLY = ('flipbook', {'first': 6, 'last': 63})
PUFFS = ('flipbook', {'columns': 2, 'rows': 2, 'last': 3, 'play': 'random'})


def light(id, colour, reach, height, intensity, period=0, low=1.0, start=0, ticks=40, sustain=True, over=None):
    """A point light, as the old light layer said it (`convert_layers.converted` makes it a
    graph with a Light node)."""
    out = {'id': id, 'shape': 'light', 'colour': colour, 'accent': colour, 'durationTicks': ticks, 'count': 1,
           'size': reach, 'height': height, 'intensity': intensity}
    if sustain:
        out['sustain'] = True
    if start:
        out['startTick'] = start
    if period:
        out['motion'] = {'opacity': {'periodTicks': period, 'min': low, 'max': 1.0, 'easing': 'sine'}}
    if over:
        out['opacityOverLife'] = [{'at': t, 'value': v} for t, v in over]
    return out


def effect(id, name, description, ticks, graphs, lights=(), looping=True, lift=0.0):
    """`lift` raises every layer that many metres over the point it plays at (an effect played
    on a pool's bed that must start at its surface)."""
    e = {'id': id, 'name': name, 'description': description, 'durationTicks': ticks, 'loop': looping}
    if lights:
        e['layers'] = [dict(l, height=round(l['height'] + lift, 2)) for l in lights]
    if lift:
        graphs = [dict(g, offset=[0.0, lift, 0.0]) for g in graphs]
    e['graphs'] = graphs
    return convert_layers.converted(e)


# -- Palettes (linear RGBA keys over life) ------------------------------------------------

NONE = [0, 0, 0, 0]
TWINKLE = [(0, 0.0), (0.12, 1.0), (0.3, 0.45), (0.48, 1.0), (0.66, 0.5), (0.84, 1.0), (1, 0.0)]
BUMP = [(0, 0.0), (0.2, 1.0), (0.8, 1.0), (1, 0.0)]
# Substance light: violet into blue, burning lilac-white at its brightest.
SUBSTANCE = [(0, NONE), (0.12, [0.8, 0.5, 1.6, 1]), (0.6, [0.45, 0.22, 1.2, 0.8]), (1, [0.12, 0.04, 0.45, 0])]
SUBSTANCE_HOT = [(0, NONE), (0.06, [1.4, 1.1, 2.0, 1]), (0.35, [0.6, 0.3, 1.4, 0.8]), (1, [0.12, 0.03, 0.4, 0])]
LILAC = [(0, NONE), (0.1, [0.95, 0.75, 1.45, 1]), (0.6, [0.6, 0.4, 1.2, 0.8]), (1, [0.18, 0.08, 0.5, 0])]
MOON = [(0, NONE), (0.2, [0.75, 0.88, 1.2, 1]), (0.8, [0.5, 0.65, 1.0, 0.8]), (1, [0.1, 0.15, 0.35, 0])]
AMBER = [(0, NONE), (0.1, [1.6, 0.85, 0.3, 1]), (0.7, [1.2, 0.5, 0.1, 0.8]), (1, [0.4, 0.1, 0.0, 0])]
CALM = [(0, NONE), (0.2, [0.55, 0.95, 1.2, 1]), (0.7, [0.35, 0.7, 1.0, 0.8]), (1, [0.05, 0.15, 0.3, 0])]


def hold(rgb, peak=0.3, fall=0.7):
    """Fade in to `rgb`, hold, fade out (additive: to black)."""
    return [(0, NONE), (peak, list(rgb) + [1]), (fall, list(rgb) + [1]), (1, NONE)]


# -- 1. The falls' foot ------------------------------------------------------------------

def falls_mist():
    """Origin: the pool's surface at the foot of the falls (place it at the water's height)."""
    glow = layer('glow', 'Tainted glow', stream(0.6), life(3.0, 4.0), shape('point', 0.15),
                 size([(0, 0.92), (0.5, 1.0), (1, 0.92)], 22.0, 26.0),
                 colour(hold([0.3, 0.12, 1.0]), 0.35, 0.45, (0, 0.2, 0)), ground('soft-dot-wide'))
    ripples = layer('ripples', 'Ripples', stream(4), life(1.4, 2.0), shape('disc', 0.04, radius=2.5),
                    size([(0, 1.0), (0.4, 2.6), (1, 4.0)], 1.8, 2.4),
                    colour([(0, NONE), (0.1, [0.4, 0.35, 1.0, 1]), (1, NONE)], 0.35, 0.6, (0, 0.1, 0.3)),
                    spin(), ground('ring-wispy'))
    churn = layer('churn', 'Foam churn', stream(28), life(0.9, 1.6), shape('disc', 0.15, radius=3.4),
                  launch('outward', 0.6, 1.8), physics(0.4, 1.2),
                  size([(0, 0.5), (0.3, 1.0), (1, 1.5)], 1.6, 3.2),
                  colour([(0, [0.88, 0.88, 1.0, 0]), (0.12, [0.86, 0.85, 1.0, 0.75]), (0.6, [0.7, 0.68, 0.95, 0.4]),
                          (1, [0.45, 0.42, 0.8, 0])]),
                  spin(0, 360, -40, 40), PUFFS, board('asset.effects.vfx.puff', blend='alpha', soft=0.4))
    plume = layer('plume', 'Spray plume', stream(7), life(2.0, 3.0), shape('disc', 0.4, radius=2.8),
                  launch('cone', 1.5, 3.0, angle=25), physics(0.2, 0.8), turbulence(0.6, 3.0, 0.4),
                  size([(0, 0.5), (1, 1.4)], 2.6, 4.2),
                  colour([(0, [0.62, 0.62, 0.92, 0]), (0.15, [0.6, 0.6, 0.92, 0.4]), (1, [0.4, 0.38, 0.72, 0])]),
                  spin(0, 360, -25, 25), SMOKE_EARLY, board('fire-smoke', blend='alpha', soft=1.0))
    mist = layer('mist', 'Rolling mist', stream(6), life(4.0, 6.0), shape('disc', 0.5, radius=3.0),
                 launch('outward', 1.0, 2.2), physics(0.08, 0.35), turbulence(0.5, 4.0, 0.3),
                 size([(0, 0.5), (1, 1.6)], 4.5, 7.0),
                 colour([(0, [0.55, 0.55, 0.85, 0]), (0.2, [0.55, 0.55, 0.85, 0.3]), (1, [0.35, 0.35, 0.65, 0])]),
                 spin(0, 360, -15, 15), SMOKE, board('fire-smoke', blend='alpha', soft=1.5))
    veil = layer('veil', 'Glowing veil', stream(2.5), life(2.5, 4.0), shape('disc', 1.4, radius=2.5),
                 launch('up', 0.4, 0.9), physics(0.0, 0.5),
                 size([(0, 0.6), (1, 1.4)], 6.0, 9.0),
                 colour(hold([0.35, 0.22, 0.95]), 0.22, 0.32, (0, 0.15, 0)), spin(), board('soft-dot-wide', soft=1.0))
    spray = layer('spray', 'Spray', stream(70), life(0.5, 1.1), shape('disc', 0.2, radius=3.6),
                  launch('cone', 4.0, 9.0, angle=58), physics(-9.8, 0.7),
                  size([(0, 1.0), (1, 0.5)], 0.2, 0.38, stretch=0.07),
                  colour([(0, NONE), (0.08, [0.85, 0.9, 1.35, 1]), (0.6, [0.5, 0.48, 1.1, 0.7]), (1, [0.1, 0.08, 0.4, 0])],
                         2.0, 5.0, (0, 0.15, 1.2)),
                  board('pin-dot', facing='velocity'))
    glints = layer('glints', 'Glints', stream(10), life(0.3, 0.7),
                   shape('cylinder', 0.3, radius=3.5, height=2.5),
                   size(TWINKLE, 0.3, 0.7), colour(SUBSTANCE_HOT, 2.0, 6.0, (0, 0.2, 2.0)), spin(),
                   board('star-glint'))
    return effect('effect.environment.falls-mist', 'Falls mist',
                  'Spray, foam and rolling mist where a waterfall lands, faintly violet.', 240,
                  [glow, ripples, mist, churn, plume, veil, spray, glints],
                  [light('light', '#9a86ff', 12.0, 2.0, 5.0, period=60, low=0.75)])


# -- 2. The sick pool ----------------------------------------------------------------------

def sick_pool():
    glow = layer('glow', 'Pool glow', stream(0.5), life(4.0, 5.0), shape('point', 0.12),
                 size([(0, 0.9), (0.5, 1.0), (1, 0.9)], 24.0, 28.0),
                 colour(hold([0.26, 0.05, 1.0]), 0.75, 0.9, (0, 0.3, 0)), ground('soft-dot-wide'))
    core = layer('core', 'Bright heart', stream(0.7), life(2.5, 3.5), shape('disc', 0.15, radius=2.5),
                 size([(0, 0.85), (0.5, 1.0), (1, 0.9)], 7.0, 10.0),
                 colour(hold([0.5, 0.25, 1.2], 0.4, 0.6), 0.35, 0.5, (0, 0.2, 0.3)), spin(),
                 ground('soft-dot-wide'))
    swirl = layer('swirl', 'Slow swirl', stream(0.4), life(5.0, 6.0), shape('point', 0.18),
                  size([(0, 0.95), (1, 1.05)], 10.0, 12.0),
                  colour(hold([0.35, 0.12, 1.0], 0.5, 0.5), 0.5, 0.6, (0, 0.25, 0.2)),
                  spin(0, 360, 8, 14), ground('swirl-blur'))
    eddy = layer('eddy', 'Counter eddy', stream(0.5), life(4.0, 5.0), shape('point', 0.22),
                 size([(0, 0.9), (1, 1.1)], 6.0, 8.0),
                 colour(hold([0.4, 0.15, 1.0], 0.5, 0.5), 0.22, 0.3, (0, 0.25, 0.2)),
                 spin(0, 360, -20, -12), ground('swirl-blur'))
    vapour = layer('vapour', 'Vapour', stream(3), life(3.5, 5.5), shape('disc', 0.6, radius=4.5),
                   launch('up', 0.3, 0.6), physics(0.0, 0.4), turbulence(0.6, 3.0, 0.3),
                   size([(0, 0.5), (1, 1.5)], 3.0, 5.0),
                   colour(hold([0.3, 0.08, 0.9], 0.3, 0.3), 0.6, 0.9, (0, 0.3, 0)),
                   spin(0, 360, -20, 20), SMOKE, board('fire-smoke', soft=1.0))
    motes = layer('motes', 'Rising motes', stream(14), life(4.0, 7.0), shape('disc', 0.3, radius=5.5),
                  launch('up', 0.25, 0.6), physics(0.08, 0.5), turbulence(0.5, 3.0, 0.3), orbit(-15, 15),
                  size(TWINKLE, 0.3, 0.6), colour(SUBSTANCE, 2.0, 6.0, (0, 0.2, 1.5), hue=0.04),
                  board('asset.effects.vfx.mote'))
    bubbles = layer('bubbles', 'Bubbles', stream(1.4), life(0.5, 0.9), shape('disc', 0.05, radius=4.5),
                    size([(0, 0.2), (0.9, 1.0), (1, 1.2)], 0.3, 0.7),
                    colour([(0, NONE), (0.3, [0.7, 0.5, 1.3, 0.8]), (0.95, [1.1, 0.9, 1.6, 1]), (1, [1.2, 1.0, 1.8, 1])],
                           0.6, 1.2),
                    emit('pop', 'death'), board('soft-dot-tight'))
    flash = layer('pop-flash', 'Pop flash', event('bubbles', 'pop'), life(0.18, 0.28),
                  size([(0, 0.3), (0.15, 1.0), (1, 0.6)], 1.2, 2.2),
                  colour(SUBSTANCE_HOT, 1.5, 3.0, (0, 0.15, 2.5)), spin(), board('star-glint'))
    ring = layer('pop-ring', 'Pop ring', event('bubbles', 'pop'), life(0.5, 0.7), shape('point', 0.05),
                 size([(0, 1.0), (1, 8.0)], 0.3, 0.4),
                 colour([(0, NONE), (0.08, [0.6, 0.35, 1.5, 1]), (1, NONE)], 1.0, 1.0, (0, 0.3, 1.2)),
                 spin(), ground('ring-clean'))
    drops = layer('pop-drops', 'Pop drops', event('bubbles', 'pop', spray=0.05, rate=160), life(0.4, 0.8),
                  shape('sphere', 0.0, radius=0.1), launch('cone', 2.0, 4.0, angle=45), physics(-9.0, 0.5),
                  size([(0, 1.0), (1, 0.6)], 0.08, 0.15, stretch=0.04),
                  colour(SUBSTANCE_HOT, 1.5, 4.0, (0, 0.2, 2.0)), board('pin-dot', facing='velocity'))
    escape = layer('pop-motes', 'Escaping motes', event('bubbles', 'pop', spray=0.1, rate=60), life(1.5, 2.5),
                   shape('sphere', 0.1, radius=0.2), launch('up', 0.6, 1.4), physics(0.1, 0.8),
                   turbulence(0.6, 2.0, 0.5), size(TWINKLE, 0.15, 0.3),
                   colour(LILAC, 1.5, 4.0, (0, 0.2, 1.5)), board('asset.effects.vfx.mote'))
    return effect('effect.environment.sick-pool', 'Sick pool',
                  'Too-bright substance: rising violet motes, wavering vapour, bubbles that burst in light.',
                  240, [glow, core, swirl, eddy, vapour, motes, bubbles, flash, ring, drops, escape],
                  [light('light', '#8a5cff', 14.0, 1.5, 6.0, period=100, low=0.7)])


# -- 3. The Hollow's breath ------------------------------------------------------------------

BEAT = 3.6  # seconds a heartbeat
# The Hollow's deep pool, metres from its bed to its surface: mission.effect_at plays on the
# ground (the bed), so Ashka's rising is lifted to the water.
DEEP_POOL = 1.9
LUB_DUB = [(0, NONE), (0.05, [0.55, 0.28, 1.25, 1]), (0.11, [0.25, 0.12, 0.7, 1]), (0.17, [0.45, 0.22, 1.05, 1]),
           (0.5, [0.15, 0.06, 0.45, 1]), (1, NONE)]


def hollow_breath():
    """Origin: the nest's foot. A 3.6 s heartbeat: each stream below births once a beat."""
    base = layer('base', 'Standing glow', stream(0.5), life(4.0, 5.0), shape('point', 0.2),
                 size([(0, 0.95), (0.5, 1.0), (1, 0.95)], 44.0, 48.0),
                 colour(hold([0.28, 0.08, 0.9]), 0.4, 0.5, (0, 0.2, 0)), ground('soft-dot-wide'))
    breath = layer('breath', 'Breath', stream(1 / BEAT), life(BEAT * 0.9), shape('point', 0.25),
                   size([(0, 0.85), (0.08, 1.05), (1, 0.92)], 40.0, 40.0),
                   colour(LUB_DUB, 1.0, 1.0, (0, 0.2, 0)), ground('soft-dot-wide'))
    heart = layer('heart', 'Heart', stream(1 / BEAT), life(BEAT * 0.9), shape('point', 3.0),
                  size([(0, 0.8), (0.06, 1.1), (0.12, 0.9), (0.18, 1.05), (1, 0.85)], 16.0, 16.0),
                  colour(LUB_DUB, 0.45, 0.45, (0, 0.2, 0)), board('soft-dot-wide', soft=3.0))
    ring = layer('pulse', 'Pulse', stream(1 / BEAT, delay=0.05), life(2.6), shape('point', 0.35),
                 size([(0, 1.0), (0.3, 3.2), (1, 5.0)], 9.0, 9.0),
                 colour([(0, NONE), (0.08, [0.6, 0.3, 1.3, 1]), (1, NONE)], 0.8, 0.8, (0, 0.2, 0.3)), spin(),
                 ground('ring-wispy'))
    echo = layer('echo', 'Echo', stream(1 / BEAT, delay=0.62), life(2.2), shape('point', 0.35),
                 size([(0, 1.0), (0.3, 2.6), (1, 4.0)], 8.0, 8.0),
                 colour([(0, NONE), (0.08, [0.5, 0.25, 1.15, 1]), (1, NONE)], 0.5, 0.5, (0, 0.2, 0.2)), spin(),
                 ground('ring-wispy'))
    haze = layer('haze', 'Haze', stream(2.0), life(6.0, 8.0), shape('disc', 1.5, radius=9.0),
                 launch('up', 0.1, 0.3), physics(0.0, 0.3), turbulence(0.4, 6.0, 0.2),
                 size([(0, 0.6), (1, 1.3)], 9.0, 14.0),
                 colour(hold([0.3, 0.1, 0.8], 0.35, 0.5), 0.35, 0.5, (0, 0.2, 0)),
                 spin(0, 360, -8, 8), SMOKE, board('fire-smoke', soft=2.0))
    spores = layer('spores', 'Spores', stream(20), life(6.0, 9.0), shape('disc', 0.5, radius=11.0),
                   launch('up', 0.4, 1.0), physics(0.06, 0.4), turbulence(0.6, 4.0, 0.25), orbit(-10, 10),
                   size(TWINKLE, 0.25, 0.5), colour(LILAC, 1.5, 5.0, (0, 0.15, 1.2), hue=0.05),
                   board('asset.effects.vfx.mote'))
    beat = layer('beat', 'Beat', stream(1 / BEAT, delay=0.12), life(0.05), shape('point', 1.0),
                 emit('exhale', 'birth'))
    exhale = layer('exhale', 'Exhaled spores', event('beat', 'exhale', spray=0.25, rate=160), life(2.5, 4.0),
                   shape('disc', 0.0, radius=5.0), launch('cone', 2.0, 4.5, angle=55), physics(0.2, 1.2),
                   turbulence(0.5, 3.0, 0.4), size(TWINKLE, 0.25, 0.5),
                   colour(LILAC, 2.0, 6.0, (0, 0.2, 1.5), hue=0.05), board('asset.effects.vfx.mote'))
    return effect('effect.environment.hollow-breath', 'Hollow breath',
                  'A violet glow that beats like a heart, haze and spores rising into the night.', 288,
                  [base, breath, ring, echo, haze, heart, spores, beat, exhale],
                  [light('light', '#8a5cff', 24.0, 4.0, 12.0, period=int(BEAT * 40), low=0.45)])


# -- 4. The moonbeam -----------------------------------------------------------------------

SHAFT = [1.6, 18.0, 0.8]  # its slant and length (m)


def moonbeam():
    """Origin: the ledge's floor where the light lands; the shaft leans in from above."""
    main = layer('shaft', 'Shaft', stream(0.6), life(5.0, 6.0), shape('point', 9.0),
                 size([(0, 0.95), (1, 1.05)], 15.0, 17.0),
                 colour(hold([0.42, 0.58, 1.0], 0.3, 0.7), 0.3, 0.38, (0, 0.15, 0)),
                 board('soft-beam', facing='axis', axis=SHAFT, soft=1.5))
    rays = layer('rays', 'Rays', stream(3), life(3.0, 5.0), shape('disc', 9.0, radius=2.2),
                 size([(0, 0.8), (1, 1.1)], 3.0, 6.0),
                 colour(hold([0.5, 0.65, 1.05], 0.3, 0.7), 0.25, 0.5, (0, 0.15, 0.1)),
                 board('soft-beam-thin', facing='axis', axis=SHAFT, soft=1.5))
    pool = layer('pool', 'Light pool', stream(0.5), life(4.0, 5.0), shape('point', 0.15),
                 size([(0, 0.95), (0.5, 1.0), (1, 0.95)], 18.0, 22.0),
                 colour(hold([0.4, 0.56, 1.0]), 0.5, 0.6, (0, 0.15, 0)), ground('soft-dot-wide'))
    spot = layer('spot', 'Bright spot', stream(0.6), life(3.0, 4.0), shape('point', 0.2),
                 size([(0, 0.95), (0.5, 1.0), (1, 0.95)], 7.0, 9.0),
                 colour(hold([0.6, 0.74, 1.1]), 0.25, 0.32), ground('soft-disc'))
    dust = layer('dust', 'Dust motes', stream(10), life(5.0, 8.0),
                 ('shape', {'shape': 'cylinder', 'radius': 3.2, 'height': 8.0, 'offset': [0.0, 1.0, 0.0]}),
                 launch('random', 0.02, 0.1), physics(-0.03, 0.6), turbulence(0.25, 2.0, 0.2), orbit(-12, 12),
                 size(TWINKLE, 0.22, 0.4), colour(MOON, 2.5, 7.0, (0, 0.1, 1.4)), board('pin-dot'))
    glints = layer('glints', 'Glints', stream(2), life(0.6, 1.2),
                   ('shape', {'shape': 'cylinder', 'radius': 2.5, 'height': 7.0, 'offset': [0.0, 1.0, 0.0]}),
                   physics(-0.05, 0.5), size(TWINKLE, 0.5, 1.1), colour(MOON, 2.0, 5.0, (0, 0.1, 1.5)), spin(),
                   board('star-glint'))
    return effect('effect.environment.moonbeam', 'Moonbeam',
                  'A shaft of silver moonlight, dust turning slowly in it.', 240,
                  [pool, spot, main, rays, dust, glints],
                  [light('light', '#b8ccff', 12.0, 8.0, 6.0, period=160, low=0.85)])


# -- 5. The lantern road ---------------------------------------------------------------------

def lantern_motes():
    """Origin: the lantern's flame (a lantern post: x -0.47, y 3.25 on the post)."""
    motes = layer('motes', 'Motes', stream(3), life(3.0, 5.0), shape('sphere', 0.0, radius=1.4),
                  launch('random', 0.05, 0.2), physics(0.0, 0.6), turbulence(0.8, 1.5, 0.5), orbit(-40, 40),
                  size(TWINKLE, 0.2, 0.36), colour(AMBER, 2.0, 6.0, (0, 0.15, 1.4)), board('asset.effects.vfx.mote'))
    halo = layer('halo', 'Halo', stream(0.6), life(2.5, 3.5), shape('point'),
                 size([(0, 0.9), (0.5, 1.0), (1, 0.9)], 3.0, 3.6),
                 colour(hold([1.2, 0.55, 0.15]), 0.6, 0.75, (0, 0.1, 0)), board('soft-dot-wide', soft=0.5))
    return effect('effect.environment.lantern-motes', 'Lantern motes', 'Amber motes drifting round a lantern.', 200,
                  [halo, motes])


def dead_lantern_wisp():
    """Origin: the dead lantern's wick (a lantern post: x -0.47, y 3.25 on the post)."""
    wisp = layer('wisp', 'Wisp', stream(4), life(3.5, 5.0), shape('sphere', 0.0, radius=0.06),
                 launch('up', 0.6, 0.9), physics(0.1, 0.5, wind=(0.2, 0.55, 0.05)), turbulence(0.45, 1.2, 0.6),
                 size([(0, 0.25), (1, 1.3)], 1.0, 1.4),
                 colour([(0, [0.62, 0.67, 0.82, 0]), (0.1, [0.6, 0.65, 0.8, 0.45]), (0.5, [0.52, 0.57, 0.72, 0.25]),
                         (1, [0.35, 0.38, 0.5, 0])]),
                 spin(0, 360, -30, 30), SMOKE, board('fire-smoke', blend='alpha', soft=0.3))
    ember = layer('ember', 'Last ember', stream(0.35), life(1.0, 2.0), shape('point'),
                  size(BUMP, 0.16, 0.24), colour([(0, NONE), (0.3, [1.0, 0.3, 0.08, 1]), (1, NONE)], 1.2, 2.0),
                  board('asset.effects.vfx.mote'))
    return effect('effect.environment.dead-lantern-wisp', 'Dead lantern wisp',
                  'A thin cold wisp of smoke from a lantern gone out.', 160, [wisp, ember])


# -- 6. The scenes' one-shots ------------------------------------------------------------------

def ashka_rises():
    """The Reaver Queen surging up out of the deep pool (3 s): the pool draws in, erupts."""
    T = 0.6  # the eruption
    gather = layer('gather', 'Gathering ring', burst(1), life(T + 0.05), shape('point', 0.15),
                   size([(0, 1.0), (1, 0.2)], 12.0, 12.0),
                   colour([(0, NONE), (0.85, [0.7, 0.4, 1.5, 1]), (1, NONE)], 0.8, 0.8, (0, 0.1, 1.5)),
                   spin(0, 360, 60, 60), ground('ring-thick'))
    swirl = layer('swirl', 'Drain', burst(2), life(T + 0.1), shape('point', 0.12),
                  size([(0, 1.3), (1, 0.6)], 9.0, 11.0),
                  colour([(0, NONE), (0.7, [0.5, 0.25, 1.2, 1]), (1, NONE)], 0.5, 0.8, (0, 0.1, 1.0)),
                  spin(0, 360, -260, -200), ground('swirl'))
    drawn = layer('drawn', 'Motes drawn in', stream(80, T), life(0.4, 0.6),
                  shape('ring', 0.4, radius=7.0), launch('outward', -16.0, -11.0), physics(0.0, 0.5),
                  size([(0, 0.5), (1, 1.0)], 0.15, 0.3, stretch=0.05),
                  colour([(0, NONE), (0.7, [0.8, 0.5, 1.6, 1]), (1, NONE)], 1.5, 4.0, (0, 0.2, 1.8)),
                  board('pin-dot', facing='velocity'))
    flash = layer('flash', 'Flash', burst(1, T), life(0.45), shape('point', 2.0),
                  size([(0, 0.2), (0.15, 1.0), (1, 0.7)], 14.0, 14.0),
                  colour(SUBSTANCE_HOT, 1.0, 1.0, (0, 0.2, 2.0)), spin(), board('burst-flash'))
    crown = layer('crown', 'Crown splash', burst(3, T), life(0.5, 0.7), shape('point', 2.5),
                  size([(0, 0.4), (0.25, 1.0), (1, 1.15)], 7.0, 10.0),
                  colour([(0, NONE), (0.1, [0.9, 0.7, 1.5, 1]), (0.5, [0.45, 0.25, 1.1, 0.6]), (1, NONE)],
                         0.6, 1.0, (0, 0.1, 1.2)),
                  spin(-15, 15), board('asset.effects.ants.liquid-splash'))
    column = layer('column', 'Column', stream(80, 0.5, T), life(0.9, 1.4),
                   shape('cylinder', 0.3, radius=1.8, height=0.5), launch('cone', 9.0, 18.0, angle=14),
                   physics(-12.0, 0.7), size([(0, 0.6), (0.3, 1.0), (1, 1.5)], 2.4, 4.4),
                   colour([(0, [1.0, 0.92, 1.3, 0]), (0.08, [1.0, 0.92, 1.3, 0.85]), (0.5, [0.8, 0.7, 1.2, 0.55]),
                           (1, [0.55, 0.4, 1.1, 0])], 1.2, 1.5),
                   spin(0, 360, -90, 90), PUFFS, board('asset.effects.vfx.puff', blend='alpha', soft=0.6))
    column_glow = layer('column-glow', 'Column light', stream(40, 0.45, T), life(0.5, 0.8),
                        shape('cylinder', 0.3, radius=1.4, height=0.5), launch('cone', 10.0, 18.0, angle=12),
                        physics(-12.0, 0.8), size([(0, 0.6), (0.3, 1.0), (1, 1.2)], 2.5, 4.5),
                        colour(SUBSTANCE, 1.0, 1.6, (0, 0.2, 1.2)), spin(), board('soft-dot-tight'))
    surge = layer('surge', 'Surge', stream(40, 0.5, T), life(0.3, 0.5), shape('disc', 0.5, radius=2.0),
                  launch('cone', 18.0, 30.0, angle=8), physics(0.0, 3.0),
                  size([(0, 1.0), (1, 0.4)], 0.4, 0.9, stretch=0.08),
                  colour(SUBSTANCE_HOT, 1.5, 4.0, (0, 0.2, 3.0)), board('soft-beam-thin', facing='velocity'))
    drops = layer('drops', 'Droplets', stream(220, 0.35, T), life(0.8, 1.6),
                  shape('sphere', 1.0, radius=1.4, fill='surface'), launch('cone', 6.0, 16.0, angle=55),
                  physics(-16.0, 0.5), ('bounce', {'restitution': 0.0, 'onHit': 'die'}),
                  size([(0, 1.0), (1, 0.7)], 0.14, 0.32, stretch=0.05),
                  colour(SUBSTANCE_HOT, 1.0, 5.0, (0, 0.2, 2.0)),
                  emit('land', 'bounce', chance=0.35), board('pin-dot', facing='velocity'))
    plinks = layer('plinks', 'Plinks', event('drops', 'land'), life(0.35, 0.5), shape('point', 0.05),
                   size([(0, 1.0), (1, 6.0)], 0.2, 0.3),
                   colour([(0, NONE), (0.1, [0.7, 0.5, 1.4, 1]), (1, NONE)], 0.8, 1.2, (0, 0.1, 1.2)),
                   spin(), ground('ring-clean'))
    shock = layer('shock', 'Shockwave', burst(1, T + 0.02), life(0.75), shape('point', 0.4),
                  size([(0, 1.0), (0.4, 7.0), (1, 10.0)], 2.4, 2.4),
                  colour([(0, NONE), (0.06, [0.9, 0.6, 1.7, 1]), (0.4, [0.5, 0.25, 1.2, 0.8]), (1, NONE)],
                         1.0, 1.0, (0, 0.15, 2.5)), spin(), ground('asset.effects.vfx.blast-ring'))
    wave = layer('wave', 'Second wave', burst(1, T + 0.15), life(1.1), shape('point', 0.3),
                  size([(0, 1.0), (0.5, 5.0), (1, 6.5)], 3.0, 3.0),
                  colour([(0, NONE), (0.1, [0.6, 0.35, 1.3, 1]), (1, NONE)], 0.7, 0.7, (0, 0.1, 1.5)), spin(),
                  ground('ring-wispy'))
    mist = layer('mist', 'Billowing mist', stream(26, 0.6, T + 0.05), life(1.8, 2.6),
                 shape('disc', 0.4, radius=2.0), launch('outward', 3.0, 7.0), physics(0.6, 1.2),
                 turbulence(0.6, 3.0, 0.5), size([(0, 0.4), (1, 1.0)], 4.0, 8.0),
                 colour([(0, [0.55, 0.5, 0.8, 0]), (0.12, [0.55, 0.5, 0.8, 0.42]), (1, [0.3, 0.25, 0.55, 0])]),
                 spin(0, 360, -30, 30), SMOKE_EARLY, board('fire-smoke', blend='alpha', soft=1.5))
    pool = layer('pool', 'Pool light', burst(1, T), life(2.2), shape('point', 0.15),
                 size([(0, 0.6), (0.1, 1.0), (1, 1.1)], 16.0, 16.0),
                 colour([(0, NONE), (0.06, [0.7, 0.35, 1.6, 1]), (0.4, [0.35, 0.15, 0.9, 1]), (1, NONE)],
                        0.5, 0.5), ground('soft-dot-wide', 0.3))
    motes = layer('motes', 'Lingering motes', stream(45, 1.2, T + 0.1), life(1.5, 2.5),
                  shape('disc', 0.5, radius=5.0), launch('up', 0.5, 2.0), physics(0.4, 0.8),
                  turbulence(0.8, 3.0, 0.5), orbit(-60, 60), size(TWINKLE, 0.18, 0.36),
                  colour(LILAC, 1.5, 5.0, (0, 0.2, 1.5), hue=0.05), board('asset.effects.vfx.mote'))
    return effect('effect.scene.ashka-rises', 'Ashka rises',
                  'The deep pool draws in, then erupts: a column of glowing substance, a violet shockwave, '
                  'droplets raining back.', 120,
                  [pool, gather, swirl, drawn, mist, column, column_glow, crown, flash, shock, wave, surge, drops,
                   plinks, motes],
                  [light('light', '#a07cff', 20.0, 3.0, 22.0, ticks=120, sustain=False,
                         over=[(0, 0.1), (0.18, 0.45), (0.21, 1.0), (0.45, 0.55), (1, 0.0)])],
                  looping=False, lift=DEEP_POOL)


def ashka_falls():
    """Her death (4 s): the corruption bleeds out of her as violet light and spores scattering
    upward, then the forest's own calm settles."""
    flash = layer('flash', 'Death beat', burst(1), life(0.6), shape('point', 2.0),
                  size([(0, 0.3), (0.15, 1.0), (1, 0.8)], 13.0, 13.0),
                  colour(SUBSTANCE_HOT, 1.0, 1.0, (0, 0.2, 2.0)), spin(), board('burst-flash'))
    ring = layer('ring', 'Release', burst(1, 0.02), life(1.0), shape('point', 0.3),
                 size([(0, 1.0), (0.4, 7.0), (1, 9.0)], 3.5, 3.5),
                 colour([(0, NONE), (0.06, [0.8, 0.5, 1.6, 1]), (1, NONE)], 1.0, 1.0, (0, 0.2, 1.5)), spin(),
                 ground('ring-wispy'))
    stain = layer('stain', 'Fading stain', burst(1), life(2.6), shape('point', 0.15),
                  size([(0, 0.9), (0.1, 1.0), (1, 0.7)], 28.0, 28.0),
                  colour([(0, NONE), (0.05, [0.6, 0.3, 1.4, 1]), (0.4, [0.3, 0.12, 0.8, 1]), (1, NONE)], 1.0, 1.0,
                         (0, 0.2, 0)), ground('soft-dot-wide'))
    pillar = layer('pillar', 'Light leaving', stream(10, 1.2, curve=[(0, 1.0), (1, 0.2)]), life(1.2, 1.8),
                   shape('disc', 7.0, radius=0.6), size([(0, 0.6), (0.3, 1.0), (1, 0.7)], 3.0, 6.0),
                   colour(hold([0.5, 0.25, 1.2], 0.2, 0.5), 0.4, 0.7, (0, 0.2, 0.6)),
                   board('soft-beam', facing='axis', axis=[0.0, 15.0, 0.0], soft=1.0))
    bleed = layer('bleed', 'Bleeding light', stream(45, 2.0, curve=[(0, 1.0), (1, 0.0)]), life(1.2, 1.8),
                  shape('disc', 1.0, radius=2.5), launch('cone', 2.0, 5.0, angle=30), physics(2.5, 0.6),
                  turbulence(1.0, 2.0, 0.8), size([(0, 0.5), (1, 1.2)], 2.5, 5.0),
                  colour(SUBSTANCE, 0.6, 1.0, (0, 0.2, 1.0)), spin(0, 360, -60, 60), SMOKE_EARLY,
                  board('fire-smoke', soft=1.0))
    rays = layer('rays', 'Escaping rays', stream(22, 1.4, curve=[(0, 1.0), (1, 0.0)]), life(0.5, 0.9),
                 shape('disc', 1.0, radius=2.0), launch('cone', 9.0, 16.0, angle=12), physics(0.0, 1.5),
                 size([(0, 1.0), (1, 0.5)], 0.6, 1.2, stretch=0.4),
                 colour(SUBSTANCE_HOT, 1.5, 3.5, (0, 0.2, 2.5)), board('soft-beam-thin', facing='velocity'))
    spores = layer('spores', 'Scattering spores', stream(90, 1.6, curve=[(0, 1.0), (1, 0.0)]), life(2.5, 4.0),
                   shape('sphere', 1.2, radius=2.0), launch('cone', 3.0, 7.0, angle=70), physics(0.8, 1.2),
                   turbulence(0.8, 3.0, 0.6), orbit(-60, 60), size(TWINKLE, 0.25, 0.45),
                   colour(LILAC, 2.0, 6.0, (0, 0.2, 1.5), hue=0.05), board('asset.effects.vfx.mote'))
    # The calm: the forest's own cyan night returns.
    calm_ring = layer('calm-ring', 'Calm', burst(1, 1.9), life(2.0), shape('point', 0.3),
                      size([(0, 1.0), (1, 5.0)], 6.0, 6.0),
                      colour([(0, NONE), (0.35, [0.4, 0.8, 1.0, 1]), (1, NONE)], 0.6, 0.6, (0, 0.1, 0.3)), spin(),
                      ground('ring-wispy'))
    calm_glow = layer('calm-glow', 'Calm glow', burst(1, 1.7), life(2.3), shape('point', 0.2),
                      size([(0, 0.7), (1, 1.1)], 28.0, 28.0),
                      colour([(0, NONE), (0.55, [0.3, 0.65, 0.9, 1]), (1, NONE)], 0.7, 0.7),
                      ground('soft-dot-wide'))
    settle = layer('settle', 'Settling motes', stream(24, 1.6, 1.8), life(2.0, 3.0),
                   ('shape', {'shape': 'cylinder', 'radius': 6.0, 'height': 2.0, 'offset': [0.0, 4.5, 0.0]}),
                   physics(-0.2, 0.8), turbulence(0.3, 2.0, 0.3), size(TWINKLE, 0.25, 0.4),
                   colour(CALM, 2.0, 5.0, (0, 0.15, 1.2)), board('asset.effects.vfx.mote'))
    return effect('effect.scene.ashka-falls', 'Ashka falls',
                  'The corruption bleeds out as violet light and spores, then a quiet cyan calm settles.', 160,
                  [stain, flash, ring, pillar, bleed, rays, spores, calm_glow, calm_ring, settle],
                  [light('light', '#9a70ff', 18.0, 2.0, 18.0, ticks=90, sustain=False,
                         over=[(0, 1.0), (0.3, 0.6), (1, 0.0)]),
                   light('calm', '#7ad8ff', 16.0, 3.0, 6.0, start=68, ticks=92, sustain=False,
                         over=[(0, 0.0), (0.5, 1.0), (1, 0.0)])],
                  looping=False)


def sentry_falls():
    """A mutated ant collapsing (1.5 s): a puff of pale spores, a violet flicker."""
    puff = layer('puff', 'Puff', burst(10), life(1.0, 1.5), shape('disc', 0.5, radius=1.0),
                 launch('outward', 1.2, 3.0), physics(0.4, 2.0), size([(0, 0.5), (1, 1.0)], 2.6, 4.2),
                 colour([(0, [0.8, 0.75, 0.95, 0]), (0.1, [0.78, 0.72, 0.95, 0.5]), (1, [0.55, 0.48, 0.78, 0])]),
                 spin(0, 360, -40, 40), SMOKE_EARLY, board('fire-smoke', blend='alpha', soft=0.5))
    spores = layer('spores', 'Spores', burst(40), life(0.9, 1.6), shape('sphere', 0.8, radius=0.8),
                   launch('cone', 2.0, 5.0, angle=60), physics(0.5, 2.0), turbulence(0.5, 1.5, 0.6),
                   size(TWINKLE, 0.2, 0.38), colour(LILAC, 1.5, 5.0, (0, 0.2, 1.4)),
                   board('asset.effects.vfx.mote'))
    flicker = layer('flicker', 'Flicker', burst(1), life(0.7), shape('point', 1.0),
                    size([(0, 1.0), (1, 0.8)], 6.0, 6.0),
                    colour([(0, NONE), (0.05, [0.8, 0.5, 1.6, 1]), (0.18, [0.15, 0.06, 0.4, 1]),
                            (0.3, [0.7, 0.4, 1.5, 1]), (0.45, [0.1, 0.04, 0.3, 1]), (0.6, [0.45, 0.25, 1.1, 1]),
                            (1, NONE)], 0.9, 0.9, (0, 0.2, 0.8)), board('soft-dot-wide', soft=0.5))
    ring = layer('ring', 'Ring', burst(1), life(0.6), shape('point', 0.2),
                 size([(0, 1.0), (1, 5.0)], 2.0, 2.0),
                 colour([(0, NONE), (0.08, [0.6, 0.35, 1.3, 1]), (1, NONE)], 0.8, 0.8, (0, 0.2, 0.8)), spin(),
                 ground('ring-wispy'))
    return effect('effect.scene.sentry-falls', 'Sentry falls', 'A puff of pale spores and a violet flicker.', 60,
                  [ring, puff, flicker, spores], looping=False)


ENVIRONMENT = [falls_mist, sick_pool, hollow_breath, moonbeam, lantern_motes, dead_lantern_wisp]
SCENES = [ashka_rises, ashka_falls, sentry_falls]


def write(folder, e):
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, e['id'].rsplit('.', 1)[1] + '.json')
    with open(path, 'w') as f:
        json.dump(e, f, indent=2)
        f.write('\n')
    print(os.path.relpath(path, ROOT))


if __name__ == '__main__':
    for make in ENVIRONMENT:
        write(os.path.join(ROOT, 'base', 'effects', 'environment'), make())
    for make in SCENES:
        write(os.path.join(ROOT, 'base', 'effects', 'scenes', 'hollow-brood'), make())
