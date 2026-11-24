"""Founding's effects (the ant campaign's second mission, a warm morning in an Enchanted Forest
glade): sun shafts through the canopy, pollen and fluff over the flower beds, butterflies, the
raw-substance spring, the ravine falls' spray, and the scenes' one-shots (the Queen planting her
standard, a sleeping alate's sneeze, a siphon drawing substance). Written in the authoring nodes
(D115) with the craft of skill canopy-effect-design: sunlight warm gold, substance violet to blue
with lilac-white hearts (never green), clear water white and cyan.

    python3 -I tools/effects/founding.py

Rewrites base/effects/environment/{glade-sunbeams,pollen-drift,glade-butterflies,substance-spring,
falls-spray}.json, base/effects/scenes/founding/*.json and the butterfly atlas
base/assets/effects/environment/butterfly/ (a 4 x 2 wingbeat, drawn here: no other new texture)."""
import json
import math
import os
import sys
import struct
import zlib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import convert_layers  # noqa: E402  (beside this script; -I leaves it off the path)

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FX = 'asset.effects.fx.'
VFX = 'asset.effects.vfx.'
BUTTERFLY = 'asset.effects.environment.butterfly'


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


def shape(kind='point', y=0.0, x=0.0, z=0.0, **more):
    return ('shape', dict({'shape': kind, 'offset': [x, y, z]}, **more))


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


def ground(texture, soft=0.0, **more):
    return board(texture, facing='ground', soft=soft, **more)


SMOKE = ('flipbook', {'first': 18, 'last': 63})
SMOKE_EARLY = ('flipbook', {'first': 6, 'last': 63})
PUFFS = ('flipbook', {'columns': 2, 'rows': 2, 'last': 3, 'play': 'random'})
WINGS = ('flipbook', {'columns': 4, 'rows': 2, 'last': 7, 'play': 'rate', 'fps': 26.0, 'start': 'random'})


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


def effect(id, name, description, ticks, graphs, lights=(), looping=True):
    e = {'id': id, 'name': name, 'description': description, 'durationTicks': ticks, 'loop': looping}
    if lights:
        e['layers'] = list(lights)
    e['graphs'] = graphs
    return convert_layers.converted(e)


# Ground decals float this high (m): the glade's grass hides anything lower.
GRASS = 0.45


# -- Palettes (linear RGBA keys over life) ------------------------------------------------

NONE = [0, 0, 0, 0]
TWINKLE = [(0, 0.0), (0.12, 1.0), (0.3, 0.45), (0.48, 1.0), (0.66, 0.5), (0.84, 1.0), (1, 0.0)]
SLOW_TWINKLE = [(0, 0.0), (0.15, 1.0), (0.4, 0.55), (0.65, 1.0), (0.85, 0.7), (1, 0.0)]
BUMP = [(0, 0.0), (0.2, 1.0), (0.8, 1.0), (1, 0.0)]
# Morning sun: honey gold, white-gold at its hottest.
SUN = [(0, NONE), (0.15, [1.3, 0.95, 0.5, 1]), (0.7, [1.0, 0.65, 0.25, 0.8]), (1, [0.35, 0.15, 0.03, 0])]
SUN_HOT = [(0, NONE), (0.06, [1.8, 1.45, 0.9, 1]), (0.35, [1.2, 0.8, 0.3, 0.8]), (1, [0.35, 0.12, 0.02, 0])]
POLLEN = [(0, NONE), (0.12, [1.4, 1.05, 0.3, 1]), (0.7, [1.1, 0.75, 0.15, 0.8]), (1, [0.3, 0.15, 0.0, 0])]
# Substance: violet into blue, burning lilac-white at its brightest.
SUBSTANCE = [(0, NONE), (0.12, [0.8, 0.5, 1.6, 1]), (0.6, [0.45, 0.22, 1.2, 0.8]), (1, [0.12, 0.04, 0.45, 0])]
SUBSTANCE_HOT = [(0, NONE), (0.06, [1.4, 1.1, 2.0, 1]), (0.35, [0.6, 0.3, 1.4, 0.8]), (1, [0.12, 0.03, 0.4, 0])]
LILAC = [(0, NONE), (0.1, [0.95, 0.75, 1.45, 1]), (0.6, [0.6, 0.4, 1.2, 0.8]), (1, [0.18, 0.08, 0.5, 0])]
# Clear water: white with a cool cyan edge, never violet.
WATER = [(0, NONE), (0.08, [1.0, 1.15, 1.25, 1]), (0.6, [0.55, 0.8, 1.0, 0.7]), (1, [0.1, 0.25, 0.4, 0])]


def hold(rgb, peak=0.3, fall=0.7):
    """Fade in to `rgb`, hold, fade out (additive: to black)."""
    return [(0, NONE), (peak, list(rgb) + [1]), (fall, list(rgb) + [1]), (1, NONE)]


def alpha_hold(rgb, a, peak=0.15, fall=0.6):
    """An alpha-blended colour fading in to `a` coverage, holding, fading out."""
    return [(0, list(rgb) + [0]), (peak, list(rgb) + [a]), (fall, list(rgb) + [a * 0.8]), (1, list(rgb) + [0])]


# -- 1. Glade sunbeams -----------------------------------------------------------------------

# The shafts lean towards the atmosphere's sun (atmosphere.enchanted-forest-morning: azimuth of
# sunDirection 0.791, 0.457 in x, z), steeper than it (62 degrees against its 24) so they read from the RTS
# camera as slanting columns and not as smears across the ground.
SUN_AZIMUTH = (0.791, 0.457)
SUN_ELEVATION = 62.0
BEAM = 22.0  # metres of shaft (a soft disc stretched along it: even light fading at both ends)
SINK = 3.0  # metres of it under the ground, so its lit foot meets the ground


def shaft_axis(length=BEAM):
    ax, az = SUN_AZIMUTH
    n = math.hypot(ax, az)
    e = math.radians(SUN_ELEVATION)
    return [round(math.cos(e) * ax / n * length, 3), round(math.sin(e) * length, 3),
            round(math.cos(e) * az / n * length, 3)]


def glade_sunbeams():
    """Origin: the glade floor at the middle of the lit area (about 20 m across)."""
    axis = shaft_axis()
    r = (BEAM / 2 - SINK) / BEAM
    mid = [axis[0] * r, axis[1] * r, axis[2] * r]
    # (foot x, foot z, shaft width, pool size, weight): one big shaft, two smaller, one thin.
    feet = [(0.0, 0.0, 6.0, 13.0, 1.0), (-7.0, 4.0, 4.0, 9.0, 0.8), (6.0, -5.5, 3.2, 8.0, 0.75),
            (-3.0, -8.0, 2.0, 5.0, 0.6)]
    graphs = []
    for i, (fx, fz, w, pool, k) in enumerate(feet):
        graphs.append(layer('pool-%d' % i, 'Sun pool %d' % (i + 1), stream(0.45), life(5.0, 6.5),
                            shape('point', GRASS, fx, fz),
                            size([(0, 0.92), (0.5, 1.0), (1, 0.95)], pool, pool * 1.15),
                            colour(hold([1.0, 0.72, 0.36], 0.3, 0.65), 0.42 * k, 0.5 * k, (0, 0.15, 0)),
                            spin(), ground('soft-dot-wide', 1.0)))
        graphs.append(layer('haze-%d' % i, 'Shaft haze %d' % (i + 1), stream(0.5), life(5.0, 7.0),
                            shape('point', mid[1], fx + mid[0], fz + mid[2]),
                            size([(0, 0.9), (1, 1.06)], w, w * 1.15),
                            colour(hold([1.0, 0.78, 0.42], 0.3, 0.65), 0.13 * k, 0.17 * k, (0, 0.15, 0)),
                            board('soft-disc', facing='axis', axis=axis, soft=2.0)))
        # The shaft itself: a bundle of thin rays crossfading, so it is striated, never a slab.
        graphs.append(layer('rays-%d' % i, 'Shaft rays %d' % (i + 1), stream(0.5 + w * 0.3), life(4.0, 7.0),
                            ('shape', {'shape': 'disc', 'radius': w * 0.38,
                                       'offset': [fx + mid[0], mid[1], fz + mid[2]]}),
                            size([(0, 0.85), (1, 1.1)], 0.6, 1.9),
                            colour(hold([1.1, 0.84, 0.48], 0.35, 0.65), 0.2 * k, 0.5 * k, (0, 0.15, 0)),
                            board('soft-disc', facing='axis', axis=axis, soft=2.0)))
    dust = layer('dust', 'Dust motes', stream(12), life(6.0, 10.0),
                 ('shape', {'shape': 'cylinder', 'radius': 7.0, 'height': 9.0,
                            'offset': [axis[0] * 0.2, 1.0, axis[2] * 0.2]}),
                 launch('random', 0.02, 0.12), physics(-0.02, 0.6), turbulence(0.3, 3.0, 0.15),
                 size(SLOW_TWINKLE, 0.3, 0.5), colour(SUN, 1.2, 3.5, (0, 0.15, 1.0), hue=0.03),
                 board('pin-dot'))
    glints = layer('glints', 'Glints', stream(2.0), life(0.6, 1.2),
                   ('shape', {'shape': 'cylinder', 'radius': 6.0, 'height': 8.0,
                              'offset': [axis[0] * 0.2, 1.5, axis[2] * 0.2]}),
                   physics(-0.05, 0.5), size(TWINKLE, 0.5, 1.0), colour(SUN_HOT, 1.5, 4.0, (0, 0.1, 1.5)),
                   spin(), board('star-glint'))
    return effect('effect.environment.glade-sunbeams', 'Glade sunbeams',
                  'Morning shafts of sun through the canopy, golden dust turning in them.', 240,
                  graphs + [dust, glints])


# -- 2. Pollen drift -------------------------------------------------------------------------

BREEZE = (0.45, 0.0, 0.2)  # m/s, the same lazy breeze as the dandelion fluff


def pollen_drift():
    """Origin: the middle of a flower bed (about 14 m across)."""
    haze = layer('haze', 'Golden air', stream(0.4), life(5.0, 6.5), shape('point', GRASS),
                 size([(0, 0.92), (0.5, 1.0), (1, 0.95)], 14.0, 16.0),
                 colour(hold([1.0, 0.75, 0.3], 0.35, 0.65), 0.08, 0.1, (0, 0.15, 0)), ground('soft-dot-wide'))
    pollen = layer('pollen', 'Pollen', stream(20), life(5.0, 8.0),
                   ('shape', {'shape': 'cylinder', 'radius': 6.5, 'height': 1.5, 'offset': [-1.5, 0.4, -0.6]}),
                   launch('up', 0.05, 0.35), physics(0.03, 0.7, wind=BREEZE), turbulence(0.5, 2.5, 0.3),
                   size(TWINKLE, 0.14, 0.26), colour(POLLEN, 1.5, 4.5, (0, 0.2, 1.1), hue=0.03),
                   board('asset.effects.vfx.mote'))
    grains = layer('grains', 'Pollen grains', stream(10), life(3.0, 5.0),
                   ('shape', {'shape': 'cylinder', 'radius': 6.0, 'height': 1.0, 'offset': [-1.0, 0.5, 0.0]}),
                   launch('up', 0.1, 0.4), physics(0.0, 0.8, wind=BREEZE), turbulence(0.6, 1.5, 0.4),
                   size(BUMP, 0.1, 0.16), colour(POLLEN, 3.0, 8.0, (0, 0.2, 1.6)), board('pin-dot'))
    fluff = layer('fluff', 'Dandelion fluff', stream(1.8), life(8.0, 12.0),
                  ('shape', {'shape': 'cylinder', 'radius': 6.0, 'height': 2.0, 'offset': [-2.0, 0.8, -0.8]}),
                  launch('up', 0.1, 0.3), physics(0.02, 0.5, wind=BREEZE), turbulence(0.35, 4.0, 0.15),
                  size(BUMP, 0.9, 1.3), colour(hold([1.0, 0.95, 0.8], 0.12, 0.8), 1.0, 1.4, (0, 0.05, 0.6)),
                  spin(0, 360, -20, 20), emit('seed', 'birth'), board('star-glint'))
    heart = layer('fluff-heart', 'Fluff heart', stream(1.8), life(8.0, 12.0),
                  ('shape', {'shape': 'cylinder', 'radius': 6.0, 'height': 2.0, 'offset': [-2.0, 0.8, -0.8]}),
                  launch('up', 0.1, 0.3), physics(0.02, 0.5, wind=BREEZE), turbulence(0.35, 4.0, 0.15),
                  size(BUMP, 0.9, 1.2), colour(hold([1.0, 0.92, 0.75], 0.12, 0.8), 0.45, 0.6, (0, 0.05, 0.3)),
                  board('soft-dot-wide'))
    glints = layer('glints', 'Sun glints', stream(2.5), life(0.5, 1.0),
                   ('shape', {'shape': 'cylinder', 'radius': 6.0, 'height': 2.0, 'offset': [0.0, 0.6, 0.0]}),
                   size(TWINKLE, 0.45, 0.9), colour(SUN_HOT, 1.5, 4.0, (0, 0.1, 1.5)), spin(), board('cross-glint'))
    return effect('effect.environment.pollen-drift', 'Pollen drift',
                  'Pollen and dandelion fluff drifting lazily over the flowers, catching the sun.', 240,
                  [haze, pollen, grains, fluff, heart, glints])


# -- 3. Butterflies ------------------------------------------------------------------------------

def butterflies(id, name, tint, glow, count_rate, sizes):
    """One flight of butterflies: alpha-blended wings flapping (the atlas at 26 frames a second,
    each from a random frame), circling the bed and wandering on the turbulence, a few glints
    shed along their way."""
    flight = layer(id, name, stream(count_rate), life(9.0, 14.0),
                   ('shape', {'shape': 'cylinder', 'radius': 6.0, 'height': 2.0, 'offset': [0.0, 1.4, 0.0]}),
                   launch('random', 0.6, 1.2), physics(0.0, 0.8), turbulence(1.0, 3.0, 0.7), orbit(-40, 40),
                   size([(0, 0.0), (0.06, 1.0), (0.94, 1.0), (1, 0.0)], *sizes, stretch=0.02),
                   colour([(0, list(tint) + [0]), (0.06, list(tint) + [1]), (0.94, list(tint) + [1]),
                           (1, list(tint) + [0])], 1.0, 1.25, hue=0.04),
                   emit(id + '-trail', 'distance', interval=0.9, chance=0.6),
                   WINGS, board(BUTTERFLY, blend='alpha', facing='velocity'))
    trail = layer(id + '-glints', name + ' glints', event(id, id + '-trail'), life(0.7, 1.3),
                  launch('random', 0.05, 0.2), physics(-0.4, 1.0),
                  size(TWINKLE, 0.18, 0.32), colour(glow, 2.0, 5.0, (0, 0.15, 1.3)), board('pin-dot'))
    return [flight, trail]


def glade_butterflies():
    """Origin: the middle of a flower bed; they circle within about 7 m, 0.5-3 m up."""
    warm = butterflies('warm', 'Sunwings', [1.15, 0.58, 0.1], POLLEN, 0.45, (3.0, 4.0))
    pale = butterflies('pale', 'Paleflies', [1.0, 0.96, 0.82], POLLEN, 0.15, (2.4, 3.2))
    blue = butterflies('blue', 'Bluewings', [0.22, 0.62, 1.15],
                       [(0, NONE), (0.12, [0.45, 1.1, 1.3, 1]), (0.7, [0.25, 0.75, 1.1, 0.8]), (1, [0.05, 0.2, 0.35, 0])],
                       0.25, (3.2, 4.2))
    return effect('effect.environment.glade-butterflies', 'Glade butterflies',
                  'A few bright butterflies fluttering round a flower bed.', 240, warm + pale + blue)


# -- 4. The substance spring ---------------------------------------------------------------------

def substance_spring():
    """Origin: the spring's surface (water: the surface, not the bed; dry ground: the ground)."""
    liquid = layer('liquid', 'Liquid', stream(0.5), life(4.0, 5.0), shape('point', 0.06),
                   size([(0, 0.94), (0.5, 1.0), (1, 0.96)], 6.5, 7.5),
                   colour(alpha_hold([0.2, 0.08, 0.55], 0.75, 0.25, 0.7)), spin(0, 360, -4, 4),
                   ground('asset.effects.vfx.mote', blend='alpha'))
    glow = layer('glow', 'Spring glow', stream(0.5), life(4.0, 5.0), shape('point', 0.1),
                 size([(0, 0.92), (0.5, 1.0), (1, 0.94)], 13.0, 15.0),
                 colour(hold([0.35, 0.12, 1.0]), 0.55, 0.7, (0, 0.25, 0)), ground('soft-dot-wide'))
    heart = layer('heart', 'Welling heart', stream(0.8), life(2.5, 3.5), shape('point', 0.14),
                  size([(0, 0.8), (0.4, 1.0), (1, 1.1)], 2.6, 3.4),
                  colour(hold([0.95, 0.75, 1.5], 0.35, 0.6), 0.55, 0.75, (0, 0.15, 0.5)), spin(),
                  ground('soft-disc'))
    swirl = layer('swirl', 'Welling swirl', stream(0.45), life(4.5, 5.5), shape('point', 0.17),
                  size([(0, 0.9), (1, 1.1)], 5.5, 6.5),
                  colour(hold([0.5, 0.25, 1.2], 0.5, 0.5), 0.45, 0.55, (0, 0.2, 0.3)),
                  spin(0, 360, 10, 16), ground('swirl-blur'))
    welling = layer('welling', 'Welling rings', stream(0.9), life(2.4, 3.0), shape('point', 0.2),
                    size([(0, 1.0), (1, 4.2)], 1.3, 1.6),
                    colour([(0, NONE), (0.15, [0.7, 0.45, 1.5, 1]), (1, NONE)], 0.45, 0.65, (0, 0.2, 0.4)),
                    spin(), ground('ring-wispy'))
    wisps = layer('wisps', 'Lilac wisps', stream(3.5), life(3.0, 4.5), shape('disc', 0.4, radius=2.2),
                  launch('up', 0.5, 1.0), physics(0.15, 0.4, wind=(0.15, 0.0, 0.1)), turbulence(0.6, 2.0, 0.4),
                  size([(0, 0.4), (1, 1.4)], 1.8, 3.2),
                  colour(hold([0.6, 0.35, 1.2], 0.25, 0.45), 0.45, 0.7, (0, 0.2, 0.3)),
                  spin(0, 360, -30, 30), SMOKE, board('fire-smoke', soft=1.0))
    motes = layer('motes', 'Rising motes', stream(9), life(3.5, 6.0), shape('disc', 0.3, radius=2.8),
                  launch('up', 0.35, 0.8), physics(0.1, 0.5), turbulence(0.5, 2.5, 0.3), orbit(-20, 20),
                  size(TWINKLE, 0.22, 0.42), colour(SUBSTANCE, 2.5, 7.0, (0, 0.2, 1.6), hue=0.04),
                  board('asset.effects.vfx.mote'))
    bubbles = layer('bubbles', 'Bubbles', stream(1.6), life(0.9, 1.6), shape('disc', 0.1, radius=1.8),
                    launch('up', 0.05, 0.15),
                    size([(0, 0.2), (0.85, 1.0), (1, 1.15)], 0.45, 0.9),
                    colour([(0, NONE), (0.3, [0.75, 0.55, 1.4, 0.9]), (0.95, [1.1, 0.95, 1.7, 1]),
                            (1, [1.2, 1.0, 1.8, 1])], 0.7, 1.2),
                    emit('pop', 'death'), board('soft-dot-tight'))
    flash = layer('pop-flash', 'Pop flash', event('bubbles', 'pop'), life(0.18, 0.28),
                  size([(0, 0.3), (0.15, 1.0), (1, 0.6)], 1.0, 1.8),
                  colour(SUBSTANCE_HOT, 1.5, 3.0, (0, 0.15, 2.5)), spin(), board('star-glint'))
    ring = layer('pop-ring', 'Pop ring', event('bubbles', 'pop'), life(0.5, 0.7), shape('point', 0.02),
                 size([(0, 1.0), (1, 6.0)], 0.3, 0.4),
                 colour([(0, NONE), (0.08, [0.7, 0.45, 1.5, 1]), (1, NONE)], 0.9, 0.9, (0, 0.3, 1.0)),
                 spin(), ground('ring-clean'))
    drops = layer('pop-drops', 'Pop drops', event('bubbles', 'pop', spray=0.05, rate=120), life(0.4, 0.7),
                  shape('sphere', 0.0, radius=0.1), launch('cone', 1.6, 3.2, angle=40), physics(-9.0, 0.5),
                  size([(0, 1.0), (1, 0.6)], 0.09, 0.16, stretch=0.04),
                  colour(SUBSTANCE_HOT, 1.5, 4.0, (0, 0.2, 2.0)), board('pin-dot', facing='velocity'))
    return effect('effect.environment.substance-spring', 'Substance spring',
                  'Raw substance welling up: a violet glow, slow bubbles, lilac wisps rising.', 240,
                  [liquid, glow, swirl, heart, welling, wisps, motes, bubbles, flash, ring, drops],
                  [light('light', '#8a5cff', 9.0, 1.5, 4.0, period=120, low=0.7)])


# -- 5. The ravine falls -----------------------------------------------------------------------

def falls_spray():
    """Origin: the water's surface where the falls land (a 9 m fall into a ravine)."""
    ripples = layer('ripples', 'Ripples', stream(4), life(1.4, 2.0), shape('disc', 0.04, radius=2.5),
                    size([(0, 1.0), (0.4, 2.6), (1, 4.0)], 1.8, 2.4),
                    colour([(0, NONE), (0.1, [0.75, 0.95, 1.1, 1]), (1, NONE)], 0.35, 0.55, (0, 0.05, 0.3)),
                    spin(), ground('ring-wispy'))
    churn = layer('churn', 'Foam churn', stream(30), life(0.9, 1.6), shape('disc', 0.15, radius=3.4),
                  launch('outward', 0.6, 1.8), physics(0.4, 1.2),
                  size([(0, 0.5), (0.3, 1.0), (1, 1.5)], 1.6, 3.2),
                  colour([(0, [0.95, 0.98, 1.0, 0]), (0.12, [0.95, 0.98, 1.0, 0.8]), (0.6, [0.85, 0.92, 1.0, 0.45]),
                          (1, [0.7, 0.82, 0.92, 0])]),
                  spin(0, 360, -40, 40), PUFFS, board('asset.effects.vfx.puff', blend='alpha', soft=0.4))
    plume = layer('plume', 'Spray plume', stream(8), life(2.0, 3.0), shape('disc', 0.4, radius=2.8),
                  launch('cone', 1.5, 3.2, angle=25), physics(0.2, 0.8), turbulence(0.6, 3.0, 0.4),
                  size([(0, 0.5), (1, 1.4)], 2.6, 4.4),
                  colour([(0, [0.9, 0.95, 1.0, 0]), (0.15, [0.9, 0.95, 1.0, 0.45]), (1, [0.75, 0.85, 0.95, 0])]),
                  spin(0, 360, -25, 25), SMOKE_EARLY, board('fire-smoke', blend='alpha', soft=1.0))
    rolling = layer('rolling', 'Rolling mist', stream(6), life(4.0, 6.0), shape('disc', 0.5, radius=3.0),
                    launch('outward', 1.0, 2.2), physics(0.08, 0.35), turbulence(0.5, 4.0, 0.3),
                    size([(0, 0.5), (1, 1.6)], 4.5, 7.0),
                    colour([(0, [0.85, 0.92, 1.0, 0]), (0.2, [0.85, 0.92, 1.0, 0.3]), (1, [0.7, 0.8, 0.9, 0])]),
                    spin(0, 360, -15, 15), SMOKE, board('fire-smoke', blend='alpha', soft=1.5))
    rising = layer('rising', 'Rising mist', stream(3.5), life(5.0, 7.0), shape('disc', 1.0, radius=3.0),
                   launch('up', 1.2, 2.2), physics(0.15, 0.3), turbulence(0.6, 4.0, 0.25),
                   size([(0, 0.5), (1, 1.8)], 4.0, 6.5),
                   colour([(0, [0.88, 0.95, 1.0, 0]), (0.25, [0.88, 0.95, 1.0, 0.26]), (1, [0.75, 0.85, 0.95, 0])]),
                   spin(0, 360, -12, 12), SMOKE, board('fire-smoke', blend='alpha', soft=2.0))
    veil = layer('veil', 'Bright veil', stream(2.0), life(2.5, 4.0), shape('disc', 1.4, radius=2.5),
                 launch('up', 0.4, 0.9), physics(0.0, 0.5),
                 size([(0, 0.6), (1, 1.4)], 6.0, 9.0),
                 colour(hold([0.6, 0.85, 1.0]), 0.12, 0.18, (0, 0.05, 0)), spin(), board('soft-dot-wide', soft=1.0))
    spray = layer('spray', 'Spray', stream(80), life(0.5, 1.1), shape('disc', 0.2, radius=3.6),
                  launch('cone', 4.0, 9.5, angle=58), physics(-9.8, 0.7),
                  size([(0, 1.0), (1, 0.5)], 0.2, 0.38, stretch=0.07),
                  colour(WATER, 1.5, 4.0, (0, 0.05, 1.0)), board('pin-dot', facing='velocity'))
    glints = layer('glints', 'Rainbow glints', stream(16), life(0.3, 0.7),
                   shape('cylinder', 0.3, radius=3.8, height=3.5),
                   size(TWINKLE, 0.6, 1.3),
                   colour([(0, NONE), (0.08, [1.5, 0.9, 1.0, 1]), (0.4, [1.0, 0.6, 0.65, 0.8]), (1, NONE)],
                          1.5, 4.5, (0, 0.0, 1.6), hue=0.55),
                   spin(), board('star-glint'))
    return effect('effect.environment.falls-spray', 'Falls spray',
                  'Clear spray, foam and mist where a waterfall lands, glinting in the sun.', 240,
                  [ripples, rolling, churn, plume, rising, veil, spray, glints])


# -- 6. The scenes' one-shots ------------------------------------------------------------------

def standard_planted():
    """The Queen plants the colony's standard (2.5 s): a warm golden thump, petals and pollen
    blowing outward in a ring, light swelling up the standard and settling."""
    flash = layer('flash', 'Golden flash', burst(1), life(0.4), shape('point', 1.8),
                  size([(0, 0.25), (0.15, 1.0), (1, 0.8)], 8.0, 8.0),
                  colour(SUN_HOT, 0.8, 0.8, (0, 0.15, 1.2)), spin(), board('burst-flash'))
    pool = layer('pool', 'Light on the ground', burst(1), life(2.5), shape('point', GRASS),
                 size([(0, 0.5), (0.2, 1.0), (1, 1.1)], 20.0, 20.0),
                 colour([(0, NONE), (0.14, [1.2, 0.85, 0.4, 1]), (0.5, [0.8, 0.5, 0.18, 1]), (1, NONE)], 0.9, 0.9,
                        (0, 0.15, 0)), ground('soft-dot-wide', 0.3))
    bloom = layer('bloom', 'Blooming mark', burst(1), life(2.4), shape('point', GRASS + 0.05),
                  size([(0, 0.2), (0.25, 1.0), (1, 1.12)], 8.0, 8.0),
                  colour([(0, NONE), (0.2, [1.2, 0.85, 0.4, 1]), (0.55, [0.9, 0.55, 0.2, 0.8]), (1, NONE)], 0.45, 0.45,
                         (0, 0.15, 0.4)), spin(0, 360, 12, 12), ground('asset.effects.ants.living-bloom', 0.3))
    ring = layer('ring', 'Thump ring', burst(1), life(0.55), shape('point', GRASS + 0.1),
                 size([(0, 1.0), (0.4, 7.0), (1, 9.5)], 1.6, 1.6),
                 colour([(0, NONE), (0.06, [1.4, 1.05, 0.55, 1]), (0.35, [1.0, 0.6, 0.2, 0.6]), (1, NONE)],
                        0.7, 0.7, (0, 0.15, 1.0)), spin(), ground('ring-wispy'))
    wave = layer('wave', 'Breath of air', burst(1, 0.08), life(1.3), shape('point', GRASS + 0.1),
                 size([(0, 1.0), (0.5, 5.5), (1, 7.0)], 2.4, 2.4),
                 colour([(0, NONE), (0.1, [1.0, 0.8, 0.45, 1]), (1, NONE)], 0.55, 0.55, (0, 0.1, 0.8)), spin(),
                 ground('ring-wispy'))
    petals = layer('petals', 'Petals', stream(110, 0.3), life(1.6, 2.6),
                   shape('ring', 0.6, radius=0.8), launch('outward', 6.0, 13.0), physics(-0.6, 1.9),
                   turbulence(0.8, 2.0, 0.6),
                   size([(0, 0.4), (0.12, 1.0), (0.85, 1.0), (1, 0.0)], 0.7, 1.2),
                   colour([(0, [1.0, 0.62, 0.7, 0]), (0.06, [1.0, 0.62, 0.7, 1]), (0.8, [1.0, 0.7, 0.62, 0.9]),
                           (1, [0.95, 0.7, 0.55, 0])], 0.9, 1.1, hue=0.12),
                   spin(0, 360, -300, 300), board('asset.effects.ants.petal', blend='alpha'))
    pollen = layer('pollen', 'Pollen ring', stream(260, 0.25), life(1.4, 2.4),
                   shape('ring', 0.5, radius=0.6), launch('outward', 7.0, 16.0), physics(0.6, 2.4),
                   turbulence(0.8, 2.0, 0.6), size(TWINKLE, 0.16, 0.34),
                   colour(POLLEN, 1.5, 5.0, (0, 0.2, 1.6), hue=0.03), board('asset.effects.vfx.mote'))
    puffs = layer('puffs', 'Golden dust', burst(14), life(1.0, 1.7), shape('ring', 0.4, radius=1.2),
                  launch('outward', 3.0, 6.5), physics(0.3, 2.2),
                  size([(0, 0.4), (0.3, 1.0), (1, 1.5)], 2.4, 3.8),
                  colour([(0, [1.0, 0.85, 0.55, 0]), (0.1, [1.0, 0.85, 0.55, 0.55]), (1, [0.9, 0.72, 0.45, 0])]),
                  spin(0, 360, -60, 60), PUFFS, board('asset.effects.vfx.puff', blend='alpha', soft=0.5))
    column = layer('column', 'Rising light', stream(5, 0.6), life(1.4, 2.0), shape('point', 7.0),
                   size([(0, 0.6), (0.3, 1.0), (1, 0.8)], 3.0, 5.0),
                   colour(hold([1.2, 0.85, 0.4], 0.25, 0.5), 0.45, 0.6, (0, 0.15, 0.5)),
                   board('soft-beam', facing='axis', axis=[0.0, 14.0, 0.0], soft=1.0))
    rays = layer('rays', 'Rising rays', stream(26, 0.7, curve=[(0, 1.0), (1, 0.2)]), life(0.6, 1.0),
                 shape('disc', 0.8, radius=1.4), launch('cone', 7.0, 13.0, angle=8), physics(0.0, 1.5),
                 size([(0, 1.0), (1, 0.5)], 0.45, 0.9, stretch=0.35),
                 colour(SUN_HOT, 1.2, 3.0, (0, 0.15, 2.0)), board('soft-beam-thin', facing='velocity'))
    settle = layer('settle', 'Settling motes', stream(30, 1.4, 0.6), life(1.6, 2.2),
                   ('shape', {'shape': 'cylinder', 'radius': 5.5, 'height': 3.0, 'offset': [0.0, 4.0, 0.0]}),
                   physics(-0.5, 0.8), turbulence(0.3, 2.0, 0.3), size(TWINKLE, 0.22, 0.4),
                   colour(SUN, 2.0, 5.0, (0, 0.15, 1.2)), board('asset.effects.vfx.mote'))
    glints = layer('glints', 'Glints', stream(14, 1.0, 0.2), life(0.4, 0.8),
                   ('shape', {'shape': 'cylinder', 'radius': 4.0, 'height': 5.0, 'offset': [0.0, 1.0, 0.0]}),
                   size(TWINKLE, 0.6, 1.2), colour(SUN_HOT, 1.5, 4.0, (0, 0.1, 1.5)), spin(), board('star-glint'))
    return effect('effect.scene.founding.standard-planted', 'Standard planted',
                  'A warm golden thump, petals and pollen blowing outward, light swelling and settling.', 100,
                  [pool, wave, ring, puffs, column, petals, pollen, flash, rays, settle, glints],
                  [light('light', '#ffc46a', 16.0, 3.0, 14.0, ticks=100, sustain=False,
                         over=[(0, 0.2), (0.08, 1.0), (0.35, 0.65), (1, 0.0)])],
                  looping=False)


HEAD = 1.3  # metres: a sleeping alate's head over the ground


def alate_sneeze():
    """A sleeping alate sneezes (1.8 s): a quick in-breath, then a big comic puff of yellow
    pollen bursting outward and settling."""
    T = 0.3  # the sneeze, after the in-breath
    draw = layer('draw', 'In-breath', stream(110, T - 0.05), life(0.22, 0.3),
                 shape('sphere', HEAD, radius=2.4, fill='surface'), launch('outward', -10.0, -8.0),
                 size([(0, 0.5), (1, 1.0)], 0.16, 0.26, stretch=0.05),
                 colour([(0, NONE), (0.6, [1.3, 1.0, 0.3, 1]), (1, NONE)], 2.5, 5.0, (0, 0.2, 1.6)),
                 board('pin-dot', facing='velocity'))
    pop = layer('pop', 'Pff', burst(1, T), life(0.22), shape('point', HEAD),
                size([(0, 0.3), (0.2, 1.0), (1, 1.1)], 4.5, 4.5),
                colour([(0, NONE), (0.1, [1.5, 1.25, 0.5, 1]), (1, NONE)], 0.7, 0.7, (0, 0.15, 1.0)),
                board('soft-dot-wide'))
    cloud = layer('cloud', 'Pollen cloud', burst(16, T), life(1.1, 1.6), shape('sphere', HEAD, radius=0.5),
                  launch('outward', 5.0, 12.0), physics(0.3, 3.0),
                  size([(0, 0.35), (0.2, 1.0), (1, 1.6)], 3.2, 5.0),
                  colour([(0, [1.0, 0.8, 0.12, 0]), (0.06, [1.0, 0.82, 0.15, 0.95]), (0.5, [0.98, 0.8, 0.2, 0.7]),
                          (1, [0.92, 0.78, 0.3, 0])], 1.0, 1.15),
                  spin(0, 360, -90, 90), PUFFS, board('asset.effects.vfx.puff', blend='alpha', soft=0.5))
    billow = layer('billow', 'Billows', burst(7, T + 0.03), life(1.2, 1.7), shape('sphere', HEAD, radius=0.6),
                   launch('outward', 2.5, 5.5), physics(0.6, 2.5),
                   size([(0, 0.4), (1, 1.5)], 4.0, 6.0),
                   colour([(0, [1.0, 0.82, 0.2, 0]), (0.1, [1.0, 0.82, 0.2, 0.75]), (1, [0.92, 0.8, 0.35, 0])]),
                   spin(0, 360, -40, 40), SMOKE_EARLY, board('fire-smoke', blend='alpha', soft=1.0))
    grains = layer('grains', 'Pollen', burst(170, T), life(1.0, 1.6), shape('sphere', HEAD, radius=0.4),
                   launch('outward', 6.0, 16.0), physics(-1.2, 2.6), turbulence(0.6, 1.5, 0.6),
                   size(BUMP, 0.12, 0.26), colour(POLLEN, 2.0, 6.0, (0, 0.2, 1.4), hue=0.03),
                   board('asset.effects.vfx.mote'))
    specks = layer('specks', 'Specks', burst(40, T), life(0.4, 0.7), shape('sphere', HEAD, radius=0.3),
                   launch('outward', 10.0, 18.0), physics(-3.0, 2.0),
                   size([(0, 1.0), (1, 0.4)], 0.14, 0.24, stretch=0.06),
                   colour(SUN_HOT, 1.5, 3.5, (0, 0.2, 1.5)), board('pin-dot', facing='velocity'))
    dust = layer('dust', 'Dust ring', burst(1, T + 0.02), life(0.6), shape('point', GRASS),
                 size([(0, 1.0), (1, 4.0)], 2.0, 2.0),
                 colour([(0, NONE), (0.1, [1.0, 0.85, 0.35, 1]), (1, NONE)], 0.6, 0.6, (0, 0.1, 0.6)), spin(),
                 ground('ring-wispy'))
    settle = layer('settle', 'Settling pollen', stream(40, 0.9, T + 0.35), life(1.0, 1.4),
                   ('shape', {'shape': 'cylinder', 'radius': 3.5, 'height': 1.5, 'offset': [0.0, 1.8, 0.0]}),
                   physics(-0.6, 0.6), turbulence(0.4, 1.5, 0.4), size(TWINKLE, 0.14, 0.26),
                   colour(POLLEN, 1.5, 4.0, (0, 0.15, 1.2)), board('asset.effects.vfx.mote'))
    return effect('effect.scene.founding.alate-sneeze', 'Alate sneeze',
                  'A big comic puff of yellow pollen bursting out and settling.', 72,
                  [dust, billow, cloud, pop, draw, grains, specks, settle], looping=False)


TOP = 4.0  # metres: where the siphon gathers the substance (its bowl or mouth)
LIFT = (0.0, 7.0, 0.0)  # the updraft the spiral rides (drag 3 pulls it to this): about TOP in 1 s


def siphon_drawn():
    """Substance drawn calmly up into a new siphon (2 s): a violet spiral rising from the ground
    and gathering into a glow at the top."""
    pool = layer('pool', 'Draining pool', burst(1), life(2.0), shape('point', GRASS),
                 size([(0, 1.0), (1, 0.35)], 10.0, 10.0),
                 colour([(0, NONE), (0.2, [0.45, 0.2, 1.1, 1]), (0.7, [0.3, 0.1, 0.8, 1]), (1, NONE)], 0.9, 0.9,
                        (0, 0.2, 0)), ground('soft-dot-wide'))
    swirl = layer('swirl', 'Drawn swirl', burst(2), life(1.7, 1.9), shape('point', GRASS + 0.05),
                  size([(0, 1.0), (1, 0.3)], 6.0, 7.0),
                  colour([(0, NONE), (0.3, [0.55, 0.3, 1.25, 1]), (0.8, [0.45, 0.2, 1.1, 1]), (1, NONE)], 0.18, 0.24,
                         (0, 0.2, 0.3)), spin(0, 360, 120, 160), ground('swirl-blur'))
    heads = layer('heads', 'Spiral heads', stream(6, 1.2), life(0.85, 0.95),
                  shape('ring', 0.3, radius=2.8), launch('outward', -7.0, -6.6), physics(0.0, 3.0, wind=LIFT), orbit(190, 215),
                  size([(0, 0.3), (0.2, 1.0), (1, 0.6)], 0.5, 0.6),
                  colour(SUBSTANCE_HOT, 1.5, 2.0, (0, 0.2, 1.6)),
                  emit('trail', 'distance', interval=0.09), board('soft-dot-tight'))
    threads = layer('threads', 'Spiral threads', event('heads', 'trail'), life(0.35, 0.5),
                    size([(0, 1.0), (1, 0.3)], 0.45, 0.55),
                    colour(SUBSTANCE, 1.2, 1.8, (0, 0.2, 1.2)), board('soft-dot-tight'))
    spiral = layer('spiral', 'Rising motes', stream(40, 1.3), life(0.8, 1.0),
                   shape('ring', 0.2, radius=2.8), launch('outward', -7.2, -6.0), physics(0.0, 3.0, wind=LIFT), orbit(200, 250),
                   size([(0, 0.3), (0.2, 1.0), (1, 0.6)], 0.25, 0.4, stretch=0.12),
                   colour(SUBSTANCE, 1.5, 4.0, (0, 0.2, 1.6), hue=0.04), board('soft-dot-tight', facing='velocity'))
    strands = layer('strands', 'Liquid strands', stream(28, 1.2, 0.1), life(0.8, 0.95),
                    shape('ring', 0.2, radius=2.2), launch('outward', -5.4, -4.8), physics(0.0, 3.0, wind=LIFT), orbit(210, 240),
                    size([(0, 0.4), (0.2, 1.0), (1, 0.5)], 0.18, 0.28, stretch=0.2),
                    colour(SUBSTANCE_HOT, 2.0, 5.0, (0, 0.2, 2.0)), board('pin-dot', facing='velocity'))
    column = layer('column', 'Faint column', stream(4, 1.4), life(0.8, 1.1), shape('point', TOP / 2),
                   size([(0, 0.6), (0.4, 1.0), (1, 0.8)], 1.6, 2.4),
                   colour(hold([0.5, 0.25, 1.2], 0.4, 0.6), 0.5, 0.65, (0, 0.2, 0.4)),
                   board('soft-beam', facing='axis', axis=[0.0, TOP, 0.0], soft=1.0))
    gather = layer('gather', 'Gathering glow', burst(1), life(2.0), shape('point', TOP),
                   size([(0, 0.4), (0.8, 1.0), (1, 0.9)], 5.0, 5.0),
                   colour([(0, NONE), (0.8, [0.75, 0.5, 1.5, 1]), (1, NONE)], 1.0, 1.0, (0, 0.2, 1.2)),
                   board('soft-dot-wide'))
    heart = layer('heart', 'Heart', burst(1, 1.3), life(0.7), shape('point', TOP),
                  size([(0, 0.3), (0.25, 1.0), (1, 0.6)], 2.2, 2.2),
                  colour(SUBSTANCE_HOT, 1.0, 1.0, (0, 0.15, 2.0)), spin(), board('star-glint'))
    halo = layer('halo', 'Settled ring', burst(1, 1.35), life(0.6), shape('point', TOP),
                 size([(0, 0.4), (1, 1.6)], 2.0, 2.0),
                 colour([(0, NONE), (0.15, [0.7, 0.45, 1.4, 1]), (1, NONE)], 0.6, 0.6, (0, 0.2, 1.0)),
                 spin(), board('ring-clean'))
    motes = layer('motes', 'Lingering motes', stream(18, 0.6, 1.3), life(0.8, 1.2),
                  shape('sphere', TOP, radius=0.8), launch('random', 0.2, 0.6), physics(0.2, 1.0),
                  size(TWINKLE, 0.18, 0.3), colour(LILAC, 1.5, 4.0, (0, 0.2, 1.4)), board('asset.effects.vfx.mote'))
    return effect('effect.scene.founding.siphon-drawn', 'Siphon drawn',
                  'Substance drawn calmly up in a violet spiral, gathering into a glow.', 80,
                  [pool, swirl, column, heads, threads, spiral, strands, gather, heart, halo, motes],
                  [light('light', '#9a6cff', 10.0, TOP, 7.0, ticks=80, sustain=False,
                         over=[(0, 0.15), (0.65, 0.9), (0.75, 1.0), (1, 0.0)])],
                  looping=False)


ENVIRONMENT = [glade_sunbeams, pollen_drift, glade_butterflies, substance_spring, falls_spray]
SCENES = [standard_planted, alate_sneeze, siphon_drawn]


# -- The butterfly atlas -----------------------------------------------------------------------

CELL = 128  # px a frame; 4 x 2 frames: one wingbeat, open, rising, closed, falling


def _wing(x, y, cx, cy, rx, ry, angle):
    """Normalised radius of (x, y) in a rotated ellipse (1 at its edge)."""
    c, s = math.cos(angle), math.sin(angle)
    dx, dy = x - cx, y - cy
    u, v = dx * c + dy * s, -dx * s + dy * c
    return math.hypot(u / rx, v / ry)


def _butterfly(x, y, opening):
    """(grey, alpha) of a butterfly seen from above, head up (+y), wings opened `opening` (0-1:
    raised wings foreshorten towards the body). Grey: pale wing with a dark border and pale
    spots, dark body; colour comes from the layer."""
    if abs(x) < 0.055 and -0.42 < y < 0.36:  # body
        return 0.12, 1.0
    if 0.36 <= y < 0.44 and abs(x) < 0.05:  # head
        return 0.12, 1.0
    ax = abs(x)
    for t10 in range(11):  # antennae, from the head out to small clubs
        t = t10 / 10
        px, py = 0.03 + 0.17 * t, 0.42 + 0.33 * t
        if math.hypot(ax - px, y - py) < (0.018 if t < 1 else 0.035):
            return 0.15, 1.0
    if ax < 0.04:
        return 0.0, 0.0
    sx = ax / max(opening, 1e-3)  # unfold the wing
    shade = 0.55 + 0.45 * opening
    fore = _wing(sx, y, 0.42, 0.14, 0.44, 0.27, math.radians(28))
    hind = _wing(sx, y, 0.3, -0.24, 0.3, 0.24, math.radians(-25))
    r = min(fore, hind)
    if r > 1.0:
        return 0.0, 0.0
    if r > 0.72:  # the dark border, spotted pale
        spot = (fore < hind and math.hypot(sx - 0.72, y - 0.32) < 0.06) or \
               (fore < hind and math.hypot(sx - 0.6, y - 0.42) < 0.045) or \
               (hind <= fore and math.hypot(sx - 0.48, y + 0.36) < 0.045)
        return (0.95 if spot else 0.1) * shade, 1.0
    vein = 0.86 if (fore <= hind and abs(math.atan2(y - 0.05, sx) * 6) % 1.0 < 0.08) else 1.0
    return (0.78 + 0.22 * r) * vein * shade, 1.0


def butterfly_atlas():
    w, h, ss = CELL * 4, CELL * 2, 3
    rows = []
    for py in range(h):
        row = bytearray([0])
        fy, iy = divmod(py, CELL)
        for px in range(w):
            fx, ix = divmod(px, CELL)
            k = fy * 4 + fx
            opening = 0.16 + 0.84 * (0.5 + 0.5 * math.cos(2 * math.pi * k / 8))
            g = a = 0.0
            for sy in range(ss):
                for sx in range(ss):
                    x = ((ix + (sx + 0.5) / ss) / CELL) * 2.0 - 1.0
                    y = 1.0 - ((iy + (sy + 0.5) / ss) / CELL) * 2.0
                    gv, av = _butterfly(x, y, opening)
                    g += gv * av
                    a += av
            alpha = a / (ss * ss)
            grey = g / a if a else 0.0
            v = int(round(min(grey, 1.0) * 255))
            row += bytes([v, v, v, int(round(alpha * 255))])
        rows.append(bytes(row))
    raw = b''.join(rows)

    def chunk(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data) & 0xffffffff)

    png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0)) + \
        chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b'')
    folder = os.path.join(ROOT, 'base', 'assets', 'effects', 'environment', 'butterfly')
    os.makedirs(folder, exist_ok=True)
    with open(os.path.join(folder, 'image.png'), 'wb') as f:
        f.write(png)
    manifest = {
        'id': BUTTERFLY, 'name': 'Butterfly wingbeat', 'kind': 'texture',
        'tags': ['effect', 'environment', 'particle'],
        'resources': [{'role': 'image', 'index': 1, 'format': 'png'}],
        'license': 'Original procedural effect art for Under the Canopy (tools/effects/founding.py). A butterfly '
                   'seen from above, head up, one wingbeat in 4 x 2 frames (open, rising, closed, falling): pale '
                   'wings with a dark spotted border and a dark body in grey, coverage in alpha; colour comes '
                   'from the layer.'}
    with open(os.path.join(folder, 'asset.json'), 'w') as f:
        json.dump(manifest, f, indent=2)
        f.write('\n')
    print(os.path.relpath(folder, ROOT))


def write(folder, e):
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, e['id'].rsplit('.', 1)[1] + '.json')
    with open(path, 'w') as f:
        json.dump(e, f, indent=2)
        f.write('\n')
    print(os.path.relpath(path, ROOT))


if __name__ == '__main__':
    butterfly_atlas()
    for make in ENVIRONMENT:
        write(os.path.join(ROOT, 'base', 'effects', 'environment'), make())
    for make in SCENES:
        write(os.path.join(ROOT, 'base', 'effects', 'scenes', 'founding'), make())
