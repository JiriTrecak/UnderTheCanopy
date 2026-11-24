"""The Glass Road's effects (the ant campaign's third mission, a night march on a beetle road to a
beetle station that keeps raw substance in glass): humming glass tanks, crackling coil towers,
substance mist seeping over the ground, cold mist off the river, the pylons' beacons, the great
condenser waking, and the scenes' one-shots (a tunnel breaking open, a cart spilled in an
ambush, the station's gate broken). Written in the authoring nodes (D115) with the craft of
skill canopy-effect-design: substance violet to blue with lilac-white hearts (never green),
arcs violet-white, the river's mist cold blue-white, beetle brass warm, timber and dust tan.

    python3 -I tools/effects/glass_road.py

Rewrites base/effects/environment/{glass-hum,arc-crackle,substance-mist,river-mist,beacon,
condenser-glow}.json and base/effects/scenes/glass-road/*.json. No new textures."""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import convert_layers  # noqa: E402  (beside this script; -I leaves it off the path)

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FX = 'asset.effects.fx.'
VFX = 'asset.effects.vfx.'
BEETLES = 'asset.effects.beetles.'


def keys(*pairs):
    return {'keys': [{'t': t, 'v': list(v) if isinstance(v, (list, tuple)) else [v]} for t, v in pairs]}


def layer(id, name, *chain, start=0, values=()):
    """A layer: `chain` is (kind, settings[, id]) in flow order, wired out -> in. `values` are
    value nodes (id, kind, settings, the setting they drive as 'node.setting')."""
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
    for j, (vid, kind, settings, drives) in enumerate(values):
        nodes.append({'id': vid, 'kind': kind, 'at': [220.0, j * 150.0], 'inputs': dict(settings)})
        wires.append({'from': '%s.value' % vid, 'to': drives})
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


def path(a, b, arc=0.0, progress=None, id='path'):
    p = {'from': 'emitter', 'fromOffset': list(a), 'to': 'emitter', 'toOffset': list(b), 'arc': arc}
    if progress:
        p['progress'] = keys(*progress)
    return ('path', p, id)


def bounce(restitution=0.3, friction=0.5, on_hit='bounce'):
    return ('bounce', {'restitution': restitution, 'friction': friction, 'onHit': on_hit})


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


def ribbon(texture, tiling=1.0, blend='additive'):
    return ('ribbon', {'texture': texture if texture.startswith('asset.') else FX + texture,
                       'blend': blend, 'tiling': tiling})


SMOKE = ('flipbook', {'first': 18, 'last': 63})
SMOKE_EARLY = ('flipbook', {'first': 6, 'last': 63})
MIST = ('flipbook', {'first': 34, 'last': 63})  # late, thinned-out smoke: mist with no clumps
PUFFS = ('flipbook', {'columns': 2, 'rows': 2, 'last': 3, 'play': 'random'})
CHUNKS = ('flipbook', {'columns': 2, 'rows': 2, 'last': 3, 'play': 'random'})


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


# For previews on flat ground only: PREVIEW_LIFT=<m> raises the effects whose origin is up in
# the air (on a tower, a pylon) so the shot sees all of them. Never ship with it set.
LIFT = float(os.environ.get('PREVIEW_LIFT', '0'))
WATER = float(os.environ.get('PREVIEW_WATER', '0'))  # the same for the river mist over a river bed
AIRBORNE = {'effect.environment.arc-crackle', 'effect.environment.beacon'}


def effect(id, name, description, ticks, graphs, lights=(), looping=True):
    lift = LIFT if id in AIRBORNE else WATER if id == 'effect.environment.river-mist' else 0.0
    if lift:
        graphs = [dict(g, offset=[0.0, lift, 0.0]) for g in graphs]
        lights = [dict(l, height=l['height'] + lift) for l in lights]
    e = {'id': id, 'name': name, 'description': description, 'durationTicks': ticks, 'loop': looping}
    if lights:
        e['layers'] = list(lights)
    e['graphs'] = graphs
    return convert_layers.converted(e)


# Ground decals float this high (m) over the origin: grass hides anything lower.
GROUND = 0.4


# -- Palettes (linear RGBA keys over life) ------------------------------------------------

NONE = [0, 0, 0, 0]
TWINKLE = [(0, 0.0), (0.12, 1.0), (0.3, 0.45), (0.48, 1.0), (0.66, 0.5), (0.84, 1.0), (1, 0.0)]
SLOW_TWINKLE = [(0, 0.0), (0.15, 1.0), (0.4, 0.55), (0.65, 1.0), (0.85, 0.7), (1, 0.0)]
BUMP = [(0, 0.0), (0.2, 1.0), (0.8, 1.0), (1, 0.0)]
# Substance: violet into blue, burning lilac-white at its brightest.
SUBSTANCE = [(0, NONE), (0.12, [0.8, 0.5, 1.6, 1]), (0.6, [0.45, 0.22, 1.2, 0.8]), (1, [0.12, 0.04, 0.45, 0])]
SUBSTANCE_HOT = [(0, NONE), (0.06, [1.4, 1.1, 2.0, 1]), (0.35, [0.6, 0.3, 1.4, 0.8]), (1, [0.12, 0.03, 0.4, 0])]
LILAC = [(0, NONE), (0.1, [0.95, 0.75, 1.45, 1]), (0.6, [0.6, 0.4, 1.2, 0.8]), (1, [0.18, 0.08, 0.5, 0])]
# Arcs: violet-white at the strike, cooling through violet into deep blue.
ARC = [(0, [1.5, 1.35, 2.0, 1]), (0.25, [1.1, 0.85, 1.9, 1]), (0.6, [0.55, 0.3, 1.5, 0.7]), (1, [0.1, 0.03, 0.5, 0])]
SPARK = [(0, NONE), (0.04, [1.6, 1.45, 2.0, 1]), (0.3, [0.85, 0.55, 1.7, 0.9]), (1, [0.15, 0.04, 0.55, 0])]
# The moon's cold: blue-white, never violet.
MOON = [(0, NONE), (0.12, [0.75, 0.9, 1.3, 1]), (0.6, [0.45, 0.62, 1.05, 0.8]), (1, [0.08, 0.15, 0.35, 0])]
# Cold forest fireflies (the biome's own: cyan, teal).
FIREFLY = [(0, NONE), (0.08, [0.55, 1.35, 1.2, 1]), (0.8, [0.35, 1.1, 1.2, 1]), (1, [0.05, 0.3, 0.4, 0])]
# Beetle brass: warm gold glints.
BRASS = [(0, NONE), (0.05, [1.7, 1.3, 0.7, 1]), (0.35, [1.1, 0.65, 0.2, 0.8]), (1, [0.3, 0.1, 0.02, 0])]
# Dust and timber (alpha): tan and brown, never grey.
DUST = [0.5, 0.38, 0.26]
TIMBER = [0.55, 0.36, 0.2]


def hold(rgb, peak=0.3, fall=0.7):
    """Fade in to `rgb`, hold, fade out (additive: to black)."""
    return [(0, NONE), (peak, list(rgb) + [1]), (fall, list(rgb) + [1]), (1, NONE)]


def pulse(rgb, peak=0.45):
    """Swell to `rgb` at `peak` of life and ebb away (overlapping lives make a slow pulse)."""
    return [(0, NONE), (peak, list(rgb) + [1]), (1, NONE)]


def alpha_hold(rgb, a, peak=0.15, fall=0.6):
    """An alpha-blended colour fading in to `a` coverage, holding, fading out."""
    return [(0, list(rgb) + [0]), (peak, list(rgb) + [a]), (fall, list(rgb) + [a * 0.8]), (1, list(rgb) + [0])]


# -- 1. Glass hum ----------------------------------------------------------------------------

# The vessel: its glass's middle this high over the origin (the ground at its foot), this wide.
GLASS_Y = 2.2
GLASS_R = 1.3
HUM = 2.5  # seconds a pulse


def glass_hum():
    """Origin: the ground at the foot of the glass tank or vessel (about 4-6 m across)."""
    g = GLASS_Y
    pool = layer('pool', 'Light on the ground', stream(0.5), life(4.0, 5.0), shape('point', GROUND),
                 size([(0, 0.92), (0.5, 1.0), (1, 0.95)], 9.0, 10.0),
                 colour(hold([0.32, 0.12, 1.0]), 0.8, 0.95, (0, 0.2, 0)), spin(), ground('soft-dot-wide'))
    beat = layer('beat', 'Pulse on the ground', stream(1 / HUM), life(HUM), shape('point', GROUND + 0.05),
                 size([(0, 0.85), (1, 1.1)], 6.5, 6.5),
                 colour(pulse([0.55, 0.28, 1.35]), 0.9, 0.9, (0, 0.2, 0.2)), spin(), ground('soft-dot-wide'))
    halo = layer('halo', 'Halo', stream(0.5), life(4.0, 5.0), shape('point', g),
                 size([(0, 0.92), (0.5, 1.0), (1, 0.95)], 6.0, 6.8),
                 colour(hold([0.38, 0.16, 1.05]), 0.5, 0.6, (0, 0.2, 0)), board('soft-dot-wide', soft=1.0))
    swell = layer('swell', 'Pulse in the glass', stream(1 / HUM), life(HUM), shape('point', g),
                  size([(0, 0.8), (0.45, 1.0), (1, 1.15)], 4.6, 4.6),
                  colour(pulse([0.7, 0.42, 1.5]), 0.8, 0.8, (0, 0.2, 0.4)), board('soft-dot-wide', soft=1.0))
    heart = layer('heart', 'Lilac heart', stream(1 / HUM), life(HUM), shape('point', g),
                  size([(0, 0.7), (0.45, 1.0), (1, 0.8)], 2.0, 2.0),
                  colour(pulse([1.0, 0.85, 1.6]), 0.45, 0.45, (0, 0.15, 0.6)), board('soft-dot-tight', soft=1.0))
    stir = layer('stir', 'Stirring motes', stream(6), life(2.5, 4.0),
                 ('shape', {'shape': 'cylinder', 'radius': GLASS_R * 0.8, 'height': 2.6, 'offset': [0, g - 1.3, 0]}),
                 launch('up', 0.05, 0.25), physics(0.05, 0.6), orbit(25, 60), turbulence(0.3, 1.0, 0.4),
                 size(TWINKLE, 0.16, 0.3), colour(LILAC, 1.5, 4.0, (0, 0.2, 1.2), hue=0.03),
                 board('asset.effects.vfx.mote'))
    motes = layer('motes', 'Rising motes', stream(7), life(3.5, 5.5),
                  shape('disc', g + 1.3, radius=GLASS_R * 0.85),
                  launch('up', 0.35, 0.8), physics(0.12, 0.5), turbulence(0.5, 2.0, 0.35), orbit(-25, 25),
                  size(TWINKLE, 0.16, 0.34), colour(SUBSTANCE, 2.0, 6.0, (0, 0.2, 1.5), hue=0.05),
                  board('asset.effects.vfx.mote'))
    # Shimmering air over the warm glass: dim lilac haze wavering up, never a cloud.
    shimmer = layer('shimmer', 'Shimmer', stream(3.0), life(2.0, 3.0),
                    shape('disc', g + 1.1, radius=GLASS_R * 0.7),
                    launch('up', 0.5, 0.9), physics(0.2, 0.6), turbulence(0.8, 1.2, 0.8),
                    size([(0, 0.5), (1, 1.6)], 1.4, 2.2),
                    colour(hold([0.42, 0.3, 1.0], 0.25, 0.5), 0.2, 0.32, (0, 0.15, 0.1)),
                    spin(0, 360, -40, 40), SMOKE, board('fire-smoke', soft=1.0))
    # The hum itself: a faint ring of light passing out over the ground on every pulse.
    wave = layer('wave', 'Hum ring', stream(1 / HUM), life(2.0, 2.0), shape('point', GROUND + 0.08),
                 size([(0, 1.0), (1, 3.4)], 2.4, 2.4),
                 colour([(0, NONE), (0.25, [0.6, 0.35, 1.4, 1]), (1, NONE)], 0.35, 0.35, (0, 0.2, 0.6)), spin(),
                 ground('ring-wispy'))
    glints = layer('glints', 'Glass glints', stream(1.2), life(0.35, 0.7),
                   ('shape', {'shape': 'cylinder', 'radius': GLASS_R, 'inner': 0.85, 'height': 2.4,
                              'offset': [0, g - 1.2, 0]}),
                   size(TWINKLE, 0.5, 1.0), colour(SUBSTANCE_HOT, 1.5, 3.0, (0, 0.1, 1.5)), spin(),
                   board('star-glint'))
    return effect('effect.environment.glass-hum', 'Glass hum',
                  'Raw substance humming in beetle glass: a slow violet pulse, motes rising off it.', 300,
                  [pool, beat, wave, halo, swell, heart, stir, shimmer, motes, glints],
                  [light('light', '#8a5cff', 8.0, GLASS_Y, 5.0, period=int(HUM * 40), low=0.6)])


# -- 2. Arc crackle --------------------------------------------------------------------------

# The two terminals: world x -SPAN/2 and +SPAN/2 at the origin's height (effects never turn).
SPAN = 3.0
A = (-SPAN / 2, 0.0, 0.0)
B = (SPAN / 2, 0.0, 0.0)


def bolt(n, tick_rate, chance, arc, jitter):
    """One family of arcs: a hidden timer whose particles die at random moments; some deaths
    strike, each strike a cluster of heads zipping from terminal to terminal, each head dropping
    jittered points behind it that a ribbon joins into a jagged bolt."""
    tick = 'tick%d' % n
    head = 'head%d' % n
    timer = layer(tick, 'Timer %d' % n, stream(tick_rate), life(0.05, 0.7), shape('point', 0.0),
                  emit('strike', 'death', chance=chance))
    heads = layer(head, 'Arc heads %d' % n, event(tick, 'strike', spray=0.3, rate=22, curve=[(0, 1.0), (1, 0.3)]),
                  life(0.07, 0.11),
                  path(A, B, arc, progress=[(0, 0.0), (1, 1.0)]),
                  emit('trail', 'distance', interval=0.14),
                  emit('hit', 'death', chance=0.6),
                  values=[('start', 'randomRange', {'min': [A[0] - 0.25, -0.2, -0.25], 'max': [A[0] + 0.25, 0.25, 0.25]},
                           'path.fromOffset')])
    points = layer('bolt%d' % n, 'Bolt %d' % n, event(head, 'trail'), life(0.1, 0.17),
                   launch('random', jitter * 0.5, jitter), physics(0.0, 0.0),
                   size([(0, 1.0), (1, 0.4)], 0.3, 0.45),
                   colour(ARC, 1.6, 3.2, (0, 0.3, 1.6)), ribbon(VFX + 'bolt', 0.6))
    sparks = layer('sparks%d' % n, 'Dropping sparks %d' % n, event(head, 'hit', spray=0.06, rate=110),
                   life(0.4, 0.9), shape('sphere', 0.0, radius=0.1),
                   launch('random', 1.0, 4.0), physics(-14.0, 0.5),
                   size([(0, 1.0), (1, 0.4)], 0.07, 0.13, stretch=0.04),
                   colour(SPARK, 2.0, 5.0, (0, 0.2, 2.5)), board(BEETLES + 'spark', facing='velocity'))
    return [timer, heads, points, sparks]


def arc_crackle():
    """Origin: the middle between the two terminals on top of a coil tower (they lie along
    world x, SPAN apart)."""
    families = bolt(1, 2.2, 0.4, 0.55, 2.2) + bolt(2, 1.6, 0.35, 0.25, 2.8) + bolt(3, 1.0, 0.3, 0.9, 1.8)
    flash = layer('flash', 'Strike flash', event('tick1', 'strike'), life(0.12, 0.2), shape('point', 0.3),
                  size([(0, 0.6), (0.2, 1.0), (1, 0.9)], 4.0, 5.0),
                  colour([(0, NONE), (0.1, [0.6, 0.32, 1.5, 1]), (1, NONE)], 0.14, 0.18, (0, 0.2, 0.8)),
                  board('soft-dot-wide'))
    flash2 = layer('flash2', 'Strike flash 2', event('tick2', 'strike'), life(0.12, 0.2), shape('point', 0.3),
                   size([(0, 0.6), (0.2, 1.0), (1, 0.9)], 3.5, 4.5),
                   colour([(0, NONE), (0.1, [0.6, 0.32, 1.5, 1]), (1, NONE)], 0.1, 0.14, (0, 0.2, 0.8)),
                   board('soft-dot-wide'))
    graphs = []
    for side, (x, _, _) in (('a', A), ('b', B)):
        graphs.append(layer('corona-' + side, 'Terminal glow ' + side, stream(0.6), life(2.5, 3.5),
                            shape('point', 0.0, x),
                            size([(0, 0.9), (0.5, 1.0), (1, 0.95)], 1.8, 2.3),
                            colour(hold([0.55, 0.3, 1.3]), 0.4, 0.5, (0, 0.2, 0.4)), board('soft-dot-wide')))
        graphs.append(layer('fizz-' + side, 'Fizz ' + side, stream(16), life(0.04, 0.09),
                            shape('sphere', 0.0, x, radius=0.15),
                            launch('random', 4.0, 8.0),
                            size([(0, 1.0), (1, 0.6)], 0.06, 0.1, stretch=0.03),
                            colour(ARC, 1.5, 3.5, (0, 0.2, 2.0)),
                            board(BEETLES + 'spark', facing='velocity')))
        graphs.append(layer('pip-' + side, 'Terminal pip ' + side, stream(1.5), life(0.5, 0.8),
                            shape('point', 0.0, x),
                            size([(0, 0.6), (0.3, 1.0), (1, 0.7)], 0.5, 0.65),
                            colour(hold([1.2, 1.0, 1.8], 0.2, 0.6), 0.6, 1.0, (0, 0.15, 1.0)), spin(),
                            board('star-glint')))
    return effect('effect.environment.arc-crackle', 'Arc crackle',
                  'Violet-white arcs crackling between two coils at odd moments, sparks dropping.', 400,
                  graphs + families + [flash, flash2])


# -- 3. Substance mist -----------------------------------------------------------------------

def substance_mist():
    """Origin: the ground in the middle of the seep (about 12 m across)."""
    glow = layer('glow', 'Seep glow', stream(0.4), life(5.0, 6.5), shape('point', GROUND),
                 size([(0, 0.92), (0.5, 1.0), (1, 0.95)], 13.0, 15.0),
                 colour(hold([0.28, 0.1, 0.85], 0.35, 0.65), 0.28, 0.34, (0, 0.2, 0)), spin(),
                 ground('soft-dot-wide'))
    pools = layer('pools', 'Seeping pools', stream(0.8), life(4.0, 6.0), shape('disc', GROUND + 0.02, radius=4.5),
                  size([(0, 0.8), (1, 1.15)], 2.2, 3.8),
                  colour(hold([0.5, 0.25, 1.3], 0.3, 0.6), 0.3, 0.5, (0, 0.2, 0.3)), spin(0, 360, -5, 5),
                  ground('soft-dot-tight'))
    # The body: ground-facing smoke lying flat, creeping outward and turning slowly.
    creep = layer('creep', 'Creeping mist', stream(4.5), life(7.0, 10.0), shape('disc', 0.5, radius=4.5),
                  launch('outward', 0.25, 0.55), physics(0.0, 0.25), turbulence(0.25, 4.0, 0.15),
                  size([(0, 0.5), (1, 1.5)], 4.5, 7.0),
                  colour(hold([0.36, 0.16, 0.95], 0.3, 0.6), 0.4, 0.6, (0, 0.2, 0.1)),
                  spin(0, 360, -8, 8), SMOKE, ground('fire-smoke', 1.0))
    # Low tufts standing off the ground (ankle-high), so it has volume from the side.
    tufts = layer('tufts', 'Low tufts', stream(5), life(4.0, 6.0), shape('disc', 0.35, radius=5.0),
                  launch('outward', 0.1, 0.3), physics(0.04, 0.3), turbulence(0.3, 2.5, 0.25),
                  size([(0, 0.4), (1, 1.3)], 1.6, 2.6),
                  colour(hold([0.4, 0.2, 1.0], 0.3, 0.55), 0.2, 0.32, (0, 0.2, 0.1)),
                  spin(0, 360, -15, 15), SMOKE, board('fire-smoke', soft=1.2))
    shade = layer('shade', 'Dark under-mist', stream(1.2), life(6.0, 8.0), shape('disc', 0.3, radius=3.5),
                  launch('outward', 0.1, 0.3), physics(0.0, 0.3),
                  size([(0, 0.6), (1, 1.3)], 5.0, 7.0),
                  colour(alpha_hold([0.06, 0.02, 0.14], 0.3, 0.3, 0.6)), spin(0, 360, -5, 5),
                  ground('asset.effects.vfx.mote', blend='alpha'))
    motes = layer('motes', 'Low motes', stream(6), life(3.0, 5.0), shape('disc', 0.3, radius=5.5),
                  launch('up', 0.1, 0.3), physics(0.03, 0.6), turbulence(0.4, 2.0, 0.3),
                  size(TWINKLE, 0.12, 0.24), colour(SUBSTANCE, 1.5, 4.5, (0, 0.2, 1.4), hue=0.05),
                  board('asset.effects.vfx.mote'))
    return effect('effect.environment.substance-mist', 'Substance mist',
                  'Low violet mist creeping over the ground where substance seeps.', 360,
                  [shade, glow, pools, creep, tufts, motes])


# -- 4. River mist ---------------------------------------------------------------------------

# Downstream (world x, z) at the causeway: the river runs south and a little east into the lake.
DOWNSTREAM = (0.35, 0.94)
DRIFT = 0.45  # m/s


def river_mist():
    """Origin: the water's surface in the middle of the river (about 16 m across)."""
    dx, dz = DOWNSTREAM
    wind = (dx * DRIFT, 0.0, dz * DRIFT)
    up = (-dx * 3.0, 0.0, -dz * 3.0)  # births shifted upstream so the drift carries them over the middle
    banks = layer('banks', 'Mist banks', stream(2.6), life(8.0, 12.0),
                  ('shape', {'shape': 'disc', 'radius': 7.5, 'offset': [up[0], 0.9, up[2]]}),
                  physics(0.0, 0.4, wind=wind), turbulence(0.25, 6.0, 0.12),
                  size([(0, 0.6), (0.5, 1.0), (1, 1.3)], 8.0, 12.0),
                  colour(alpha_hold([0.7, 0.82, 0.96], 0.22, 0.3, 0.65)), spin(0, 360, -4, 4),
                  ground(VFX + 'mote', 2.0, blend='alpha'))
    # The moon in the mist: a dim cold sheen that keeps it reading at night.
    sheen = layer('sheen', 'Moonlit sheen', stream(1.8), life(8.0, 11.0),
                  ('shape', {'shape': 'disc', 'radius': 7.0, 'offset': [up[0], 1.1, up[2]]}),
                  physics(0.0, 0.4, wind=wind), turbulence(0.25, 6.0, 0.12),
                  size([(0, 0.6), (0.5, 1.0), (1, 1.3)], 8.0, 12.0),
                  colour(hold([0.42, 0.58, 0.95], 0.35, 0.6), 0.1, 0.14, (0, 0.1, 0)), spin(0, 360, -4, 4),
                  ground(VFX + 'mote', 2.0))
    # Breathing: wisps lifting off the water and leaning downstream as they rise.
    breath = layer('breath', 'Breath', stream(3, curve=[(0, 0.4), (0.25, 1.0), (0.5, 0.5), (0.75, 1.0), (1, 0.4)]),
                   life(4.0, 6.0),
                   ('shape', {'shape': 'disc', 'radius': 7.0, 'offset': [up[0] * 0.5, 0.3, up[2] * 0.5]}),
                   launch('up', 0.3, 0.6), physics(0.05, 0.5, wind=(wind[0] * 1.2, 0.25, wind[2] * 1.2)),
                   turbulence(0.4, 3.0, 0.25),
                   size([(0, 0.4), (1, 1.6)], 3.0, 5.0),
                   colour(alpha_hold([0.75, 0.86, 1.0], 0.09, 0.25, 0.55)), spin(0, 360, -12, 12),
                   MIST, board('fire-smoke', blend='alpha', soft=1.5))
    glow = layer('breath-glow', 'Breath glow', stream(2.2), life(4.0, 6.0),
                 ('shape', {'shape': 'disc', 'radius': 7.0, 'offset': [up[0] * 0.5, 0.3, up[2] * 0.5]}),
                 launch('up', 0.3, 0.6), physics(0.05, 0.5, wind=(wind[0] * 1.2, 0.25, wind[2] * 1.2)),
                 turbulence(0.4, 3.0, 0.25),
                 size([(0, 0.4), (1, 1.6)], 3.0, 5.0),
                 colour(hold([0.45, 0.62, 1.0], 0.3, 0.55), 0.08, 0.13, (0, 0.1, 0)), spin(0, 360, -12, 12),
                 MIST, board('fire-smoke', soft=1.5))
    motes = layer('motes', 'Cold motes', stream(4), life(3.0, 6.0),
                  ('shape', {'shape': 'cylinder', 'radius': 7.5, 'height': 1.5, 'offset': [0, 0.4, 0]}),
                  physics(0.04, 0.7, wind=wind), turbulence(0.6, 4.0, 0.3),
                  size(TWINKLE, 0.14, 0.28), colour(MOON, 1.5, 4.0, (0, 0.15, 1.1)), board('pin-dot'))
    return effect('effect.environment.river-mist', 'River mist',
                  'Cold mist breathing off dark water, drifting downstream.', 400,
                  [banks, sheen, breath, glow, motes])


# -- 5. Beacon -------------------------------------------------------------------------------

def beacon():
    """Origin: the lamp at the top of a beetle lamp pylon."""
    core = layer('core', 'Flare', stream(4), life(0.5, 0.8), shape('point', 0.0),
                 size([(0, 0.85), (0.5, 1.0), (1, 0.9)], 3.0, 3.8),
                 colour(hold([1.2, 1.05, 1.7], 0.2, 0.6), 0.55, 0.8, (0, 0.12, 1.2)), spin(0, 360, -30, 30),
                 board('star-glint'))
    hot = layer('hot', 'Hot heart', stream(2), life(1.0, 1.4), shape('point', 0.0),
                size([(0, 0.9), (0.5, 1.0), (1, 0.9)], 2.2, 2.6),
                colour(hold([1.0, 0.9, 1.5]), 0.8, 1.0, (0, 0.1, 1.0)), board('soft-dot-tight'))
    halo = layer('halo', 'Halo', stream(0.6), life(3.5, 4.5), shape('point', 0.0),
                 size([(0, 0.9), (0.5, 1.0), (1, 0.95)], 9.0, 10.5),
                 colour(hold([0.42, 0.22, 1.1]), 0.35, 0.42, (0, 0.2, 0.2)), board('soft-dot-wide'))
    # The sweep: two slow lights turning round the lamp, smeared along their way.
    sweep = layer('sweep', 'Sweeping halo', stream(0.5), life(5.5, 6.0),
                  shape('ring', 0.0, radius=2.6), launch('random', 0.0, 0.0), orbit(55, 55),
                  size([(0, 0.0), (0.2, 1.0), (0.8, 1.0), (1, 0.0)], 1.6, 1.6, stretch=0.9),
                  colour(hold([0.7, 0.5, 1.5], 0.2, 0.8), 0.45, 0.55, (0, 0.15, 0.6)),
                  board('soft-beam', facing='velocity'))
    ring = layer('ring', 'Halo ring', stream(1 / 3.2), life(3.2), shape('point', 0.0),
                 size([(0, 0.3), (1, 1.0)], 9.0, 9.0),
                 colour([(0, NONE), (0.2, [0.6, 0.4, 1.4, 1]), (1, NONE)], 0.35, 0.35, (0, 0.2, 0.5)),
                 board('ring-wispy'))
    shaft = layer('shaft', 'Shaft into the night', stream(1.2), life(2.5, 3.5), shape('point', 7.0),
                  size([(0, 0.9), (0.5, 1.0), (1, 0.95)], 1.4, 2.2),
                  colour(hold([0.45, 0.3, 1.1], 0.35, 0.6), 0.18, 0.26, (0, 0.15, 0.3)),
                  board('soft-beam', facing='axis', axis=[0.0, 14.0, 0.0], soft=1.0))
    motes = layer('motes', 'Drifting motes', stream(6), life(3.0, 5.0),
                  shape('sphere', 0.0, radius=2.5), launch('random', 0.1, 0.4), physics(-0.12, 0.6),
                  turbulence(0.5, 2.0, 0.3), orbit(-30, 30),
                  size(TWINKLE, 0.16, 0.32), colour(LILAC, 1.8, 5.0, (0, 0.2, 1.3), hue=0.05),
                  board('asset.effects.vfx.mote'))
    moths = layer('moths', 'Moths', stream(0.35), life(7.0, 10.0),
                  shape('sphere', 0.0, radius=2.0, fill='surface'), launch('random', 1.5, 2.5),
                  physics(0.0, 0.6), turbulence(3.5, 1.5, 1.2), orbit(110, 170),
                  size([(0, 0.0), (0.08, 1.0), (0.92, 1.0), (1, 0.0)], 1.1, 1.5, stretch=0.02),
                  colour([(0, [0.5, 0.45, 0.68, 0]), (0.08, [0.5, 0.45, 0.68, 0.8]), (0.92, [0.5, 0.45, 0.68, 0.8]),
                          (1, [0.5, 0.45, 0.68, 0])], 0.9, 1.1),
                  ('flipbook', {'columns': 4, 'rows': 2, 'last': 7, 'play': 'rate', 'fps': 30.0, 'start': 'random'}),
                  board('asset.effects.environment.butterfly', blend='alpha', facing='velocity'))
    return effect('effect.environment.beacon', 'Beacon',
                  'A violet-white flare atop a lamp pylon, its halo sweeping slowly round.', 240,
                  [halo, ring, shaft, sweep, hot, core, motes, moths],
                  [light('light', '#a07cff', 14.0, 0.0, 6.0, period=160, low=0.8)])


# -- 6. The condenser ------------------------------------------------------------------------

# The great condenser: its glass this wide (radius, m) and its crown this high.
CONDENSER_R = 3.5
CROWN = 11.0
WAKE = 2.0  # seconds: the moment it wakes (the burst), after the gathering


def condenser_wakes():
    """The great condenser wakes to the Queen's hands (5 s): light gathers at its foot, rings of
    violet climb its glass faster and faster, it wakes in a burst at the crown with a column of
    light and motes shooting up 15-20 m and a pulse ring over the ground, then settles into a
    steady glow."""
    T = WAKE
    gather = layer('gather', 'Gathering light', stream(110, T - 0.1, curve=[(0, 0.4), (1, 1.0)]), life(0.6, 0.8),
                   shape('ring', 0.6, radius=10.0), launch('outward', -15.0, -12.0), physics(0.0, 0.0),
                   orbit(40, 70),
                   size([(0, 0.4), (1, 1.0)], 0.25, 0.4, stretch=0.08),
                   colour([(0, NONE), (0.7, [0.8, 0.55, 1.6, 1]), (1, NONE)], 1.5, 4.0, (0, 0.2, 1.4)),
                   board('pin-dot', facing='velocity'))
    pool = layer('pool', 'Light on the ground', burst(1), life(5.0), shape('point', GROUND),
                 size([(0, 0.5), (T / 5, 0.9), (T / 5 + 0.06, 1.2), (1, 1.0)], 22.0, 22.0),
                 colour([(0, NONE), (T / 5 - 0.05, [0.4, 0.18, 1.1, 1]), (T / 5 + 0.04, [0.75, 0.5, 1.6, 1]),
                         (0.7, [0.38, 0.16, 1.0, 1]), (1, [0.3, 0.12, 0.85, 1])], 0.6, 0.6, (0, 0.2, 0)),
                 ground('soft-dot-wide', 0.5))
    # Rings climbing the glass: slow and few at first, then faster, then the wake.
    climb = layer('climb', 'Climbing rings', stream(5, T + 0.3, curve=[(0, 0.3), (0.8, 1.0), (1, 1.0)]),
                  life(1.4, 1.6), shape('point', 0.6), launch('up', 5.0, 6.0), physics(2.0, 0.0),
                  size([(0, 0.8), (0.2, 1.0), (1, 1.0)], CONDENSER_R * 2.4, CONDENSER_R * 2.6),
                  colour([(0, NONE), (0.15, [0.75, 0.5, 1.6, 1]), (0.7, [0.45, 0.22, 1.3, 0.8]), (1, NONE)],
                         0.6, 0.8, (0, 0.2, 1.2)),
                  spin(), ground('ring-thick'))
    climb_glow = layer('climb-glow', 'Climbing glow', stream(5, T + 0.3, curve=[(0, 0.3), (0.8, 1.0), (1, 1.0)]),
                       life(1.4, 1.6), shape('point', 0.6), launch('up', 5.0, 6.0), physics(2.0, 0.0),
                       size([(0, 0.8), (0.2, 1.0), (1, 1.0)], CONDENSER_R * 3.4, CONDENSER_R * 3.6),
                       colour([(0, NONE), (0.15, [0.45, 0.22, 1.2, 1]), (1, NONE)], 0.25, 0.3, (0, 0.2, 0.3)),
                       ground('soft-dot-wide'))
    flash = layer('flash', 'Waking flash', burst(1, T), life(0.5), shape('point', CROWN),
                  size([(0, 0.3), (0.15, 1.0), (1, 0.8)], 14.0, 14.0),
                  colour(SUBSTANCE_HOT, 0.9, 0.9, (0, 0.15, 2.5)), spin(), board('burst-flash'))
    star = layer('star', 'Waking star', burst(1, T), life(0.7), shape('point', CROWN),
                 size([(0, 0.3), (0.1, 1.0), (1, 0.5)], 7.0, 7.0),
                 colour(SUBSTANCE_HOT, 1.0, 1.0, (0, 0.1, 3.0)), spin(0, 360, 20, 20), board('star-glint'))
    shock = layer('shock', 'Pulse ring', burst(1, T + 0.05), life(0.9), shape('point', GROUND + 0.15),
                  size([(0, 1.0), (0.5, 8.0), (1, 10.0)], 3.2, 3.2),
                  colour([(0, NONE), (0.06, [0.95, 0.75, 1.8, 1]), (0.4, [0.55, 0.3, 1.4, 0.7]), (1, NONE)],
                         0.8, 0.8, (0, 0.2, 2.0)), spin(), ground('asset.effects.vfx.blast-ring'))
    echo = layer('echo', 'Echo ring', burst(1, T + 0.35), life(1.3), shape('point', GROUND + 0.12),
                 size([(0, 1.0), (0.5, 6.0), (1, 8.0)], 3.6, 3.6),
                 colour([(0, NONE), (0.1, [0.6, 0.38, 1.5, 1]), (1, NONE)], 0.5, 0.5, (0, 0.2, 1.0)), spin(),
                 ground('ring-wispy'))
    column = layer('column', 'Column of light', stream(6, 5.0 - T, T), life(1.2, 1.8),
                   shape('point', 10.0),
                   size([(0, 0.6), (0.25, 1.0), (1, 0.85)], 6.0, 8.5),
                   colour(hold([0.6, 0.35, 1.4], 0.2, 0.5), 0.75, 0.95, (0, 0.2, 0.6)),
                   board('soft-beam', facing='axis', axis=[0.0, 20.0, 0.0], soft=1.0),
                   start=0)
    rays = layer('rays', 'Rising rays', stream(34, 1.6, T, curve=[(0, 1.0), (1, 0.15)]), life(0.6, 1.0),
                 shape('disc', CROWN - 2.0, radius=CONDENSER_R * 0.6), launch('cone', 14.0, 22.0, angle=6),
                 physics(0.0, 1.2),
                 size([(0, 1.0), (1, 0.5)], 0.45, 0.9, stretch=0.4),
                 colour(SUBSTANCE_HOT, 1.2, 3.0, (0, 0.2, 2.5)), board('soft-beam-thin', facing='velocity'))
    spiral = layer('spiral', 'Spiralling motes', stream(80, 2.2, T - 0.1, curve=[(0, 1.0), (1, 0.25)]),
                   life(1.4, 2.2), shape('ring', 1.0, radius=CONDENSER_R * 1.15),
                   launch('up', 5.0, 9.0), physics(2.0, 0.8), orbit(120, 220), turbulence(0.6, 2.0, 0.5),
                   size(TWINKLE, 0.22, 0.42), colour(SUBSTANCE, 2.0, 6.0, (0, 0.2, 1.6), hue=0.05),
                   board('asset.effects.vfx.mote'))
    burst_motes = layer('burst-motes', 'Burst motes', burst(90, T), life(1.4, 2.4),
                        shape('sphere', CROWN, radius=1.0), launch('outward', 6.0, 14.0), physics(-0.4, 2.2),
                        turbulence(0.6, 2.0, 0.5),
                        size(TWINKLE, 0.2, 0.4), colour(LILAC, 2.0, 6.0, (0, 0.2, 1.6), hue=0.04),
                        board('asset.effects.vfx.mote'))
    crown = layer('crown', 'Crown glow', burst(1, T - 0.2), life(5.0 - T + 0.2), shape('point', CROWN),
                  size([(0, 0.4), (0.08, 1.2), (0.3, 1.0), (1, 0.95)], 11.0, 11.0),
                  colour([(0, NONE), (0.06, [0.85, 0.6, 1.7, 1]), (0.35, [0.5, 0.26, 1.25, 1]),
                          (1, [0.42, 0.2, 1.1, 1])], 0.5, 0.5, (0, 0.2, 0.5)),
                  board('soft-dot-wide'))
    body = layer('body', 'Glass glow', burst(1, 0.0), life(5.0), shape('point', CROWN * 0.45),
                 size([(0, 0.5), (T / 5, 0.9), (T / 5 + 0.05, 1.1), (1, 1.0)], CONDENSER_R * 4.0, CONDENSER_R * 4.0),
                 colour([(0, NONE), (T / 5 - 0.02, [0.5, 0.25, 1.3, 1]), (T / 5 + 0.06, [0.8, 0.55, 1.6, 1]),
                         (0.7, [0.45, 0.2, 1.15, 1]), (1, [0.4, 0.18, 1.05, 1])], 0.35, 0.35, (0, 0.2, 0.3)),
                 board('soft-dot-wide', soft=1.0))
    settle = layer('settle', 'Settling motes', stream(16, 5.0 - T - 0.6, T + 0.6), life(2.0, 3.0),
                   ('shape', {'shape': 'cylinder', 'radius': CONDENSER_R * 1.4, 'height': CROWN,
                              'offset': [0.0, 0.5, 0.0]}),
                   launch('up', 0.3, 0.8), physics(0.2, 0.6), turbulence(0.4, 2.5, 0.3), orbit(-30, 30),
                   size(TWINKLE, 0.2, 0.36), colour(SUBSTANCE, 2.0, 5.0, (0, 0.2, 1.4), hue=0.05),
                   board('asset.effects.vfx.mote'))
    return effect('effect.scene.glass-road.condenser-wakes', 'Condenser wakes',
                  'Violet light swelling up the great condenser, a column into the night, a pulse over the ground.',
                  200,
                  [pool, climb_glow, body, shock, echo, gather, climb, column, crown, spiral, rays, burst_motes,
                   flash, star, settle],
                  [light('light', '#9a6cff', 26.0, CROWN * 0.6, 16.0, ticks=200, sustain=False,
                         over=[(0, 0.1), (WAKE / 5 - 0.02, 0.45), (WAKE / 5 + 0.03, 1.0), (0.65, 0.55),
                               (0.92, 0.5), (1, 0.45)])],
                  looping=False)


def condenser_glow():
    """The condenser awake (loop; play it at the same point 4-4.5 s after condenser-wakes)."""
    pool = layer('pool', 'Light on the ground', stream(0.4), life(5.0, 6.0), shape('point', GROUND),
                 size([(0, 0.92), (0.5, 1.0), (1, 0.95)], 21.0, 23.0),
                 colour(hold([0.3, 0.12, 0.85], 0.3, 0.7), 0.55, 0.62, (0, 0.2, 0)), ground('soft-dot-wide', 0.5))
    body = layer('body', 'Glass glow', stream(0.5), life(4.0, 5.0), shape('point', CROWN * 0.45),
                 size([(0, 0.92), (0.5, 1.0), (1, 0.95)], CONDENSER_R * 3.8, CONDENSER_R * 4.2),
                 colour(hold([0.42, 0.2, 1.1], 0.3, 0.7), 0.3, 0.36, (0, 0.2, 0.3)), board('soft-dot-wide', soft=1.0))
    crown = layer('crown', 'Crown glow', stream(0.5), life(4.0, 5.0), shape('point', CROWN),
                  size([(0, 0.92), (0.5, 1.0), (1, 0.95)], 10.0, 11.0),
                  colour(hold([0.45, 0.22, 1.15], 0.3, 0.7), 0.42, 0.5, (0, 0.2, 0.5)), board('soft-dot-wide'))
    rings = layer('rings', 'Slow rings', stream(0.5), life(4.0, 4.5), shape('point', 0.6),
                  launch('up', 2.4, 2.6), physics(0.0, 0.0),
                  size([(0, 1.0), (1, 1.0)], CONDENSER_R * 2.4, CONDENSER_R * 2.5),
                  colour([(0, NONE), (0.2, [0.55, 0.32, 1.35, 1]), (0.7, [0.4, 0.18, 1.1, 0.6]), (1, NONE)],
                         0.4, 0.5, (0, 0.2, 0.8)), spin(), ground('ring-thick'))
    column = layer('column', 'Faint column', stream(1.2), life(2.5, 3.5), shape('point', 12.0),
                   size([(0, 0.9), (0.5, 1.0), (1, 0.9)], 3.0, 4.2),
                   colour(hold([0.5, 0.28, 1.25], 0.35, 0.6), 0.2, 0.28, (0, 0.2, 0.3)),
                   board('soft-beam', facing='axis', axis=[0.0, 18.0, 0.0], soft=1.0))
    motes = layer('motes', 'Rising motes', stream(14), life(3.0, 5.0),
                  ('shape', {'shape': 'cylinder', 'radius': CONDENSER_R * 1.3, 'height': CROWN, 'offset': [0, 0.5, 0]}),
                  launch('up', 0.6, 1.4), physics(0.25, 0.5), turbulence(0.4, 2.5, 0.3), orbit(30, 70),
                  size(TWINKLE, 0.2, 0.36), colour(SUBSTANCE, 2.0, 5.0, (0, 0.2, 1.4), hue=0.05),
                  board('asset.effects.vfx.mote'))
    return effect('effect.environment.condenser-glow', 'Condenser glow',
                  'The great condenser awake: a steady violet glow, slow rings climbing, motes rising.', 360,
                  [pool, body, rings, column, crown, motes],
                  [light('light', '#9a6cff', 22.0, CROWN * 0.6, 8.0, period=180, low=0.8)])


# -- 7-9. The scenes' one-shots -------------------------------------------------------------

def tunnel_opens():
    """Rubble breaking open on an old ant tunnel (1.5 s): a dust burst, pebbles, a breath of cold
    air out of the dark and a few fireflies startled out."""
    dust = layer('dust', 'Dust burst', stream(60, 0.2), life(0.9, 1.4), shape('disc', 0.6, radius=1.4),
                 launch('cone', 3.5, 8.0, angle=55), physics(-0.6, 2.6),
                 size([(0, 0.35), (0.25, 1.0), (1, 1.6)], 2.2, 3.6),
                 colour([(0, DUST + [0]), (0.08, DUST + [0.85]), (0.5, DUST + [0.5]), (1, DUST + [0])], 0.9, 1.1),
                 spin(0, 360, -70, 70), PUFFS, board('asset.effects.vfx.puff', blend='alpha', soft=0.5))
    roll = layer('roll', 'Rolling dust', burst(10, 0.05), life(1.1, 1.5), shape('ring', 0.4, radius=1.5),
                 launch('outward', 3.0, 6.0), physics(0.2, 2.4),
                 size([(0, 0.4), (1, 1.6)], 2.6, 3.8),
                 colour([(0, DUST + [0]), (0.1, DUST + [0.6]), (1, DUST + [0])]),
                 spin(0, 360, -40, 40), SMOKE_EARLY, board('fire-smoke', blend='alpha', soft=1.0))
    pebbles = layer('pebbles', 'Pebbles', burst(22), life(0.9, 1.4), shape('sphere', 0.6, radius=0.8),
                    launch('cone', 5.0, 10.0, angle=50), physics(-22.0, 0.3), bounce(0.3, 0.5),
                    size([(0, 1.0), (1, 1.0)], 0.22, 0.55),
                    colour([(0, [0.72, 0.64, 0.54, 1]), (0.85, [0.72, 0.64, 0.54, 1]), (1, [0.72, 0.64, 0.54, 0])],
                           0.8, 1.2),
                    spin(0, 360, -900, 900), CHUNKS, board(VFX + 'chunk', blend='alpha'))
    grit = layer('grit', 'Grit', burst(40), life(0.5, 0.9), shape('sphere', 0.6, radius=0.6),
                 launch('cone', 6.0, 12.0, angle=60), physics(-18.0, 0.5),
                 size([(0, 1.0), (1, 0.8)], 0.07, 0.13, stretch=0.03),
                 colour([(0, [0.5, 0.44, 0.36, 1]), (0.8, [0.5, 0.44, 0.36, 1]), (1, [0.5, 0.44, 0.36, 0])]),
                 board(VFX + 'mote', blend='alpha', facing='velocity'))
    # The breath of the old tunnel: a cold blue-white sigh rolling out over the ground.
    breath = layer('breath', 'Cold breath', burst(1, 0.12), life(1.3), shape('point', GROUND + 0.1),
                   size([(0, 1.0), (0.5, 6.0), (1, 7.5)], 1.6, 1.6),
                   colour([(0, NONE), (0.15, [0.55, 0.75, 1.15, 1]), (1, NONE)], 0.35, 0.35, (0, 0.1, 0.5)), spin(),
                   ground('ring-wispy'))
    sigh = layer('sigh', 'Cold sigh', stream(30, 0.35, 0.1), life(1.0, 1.4), shape('disc', 0.5, radius=0.8),
                 launch('outward', 3.0, 5.5), physics(0.4, 2.0), turbulence(0.6, 2.0, 0.5),
                 size([(0, 0.4), (1, 1.5)], 1.6, 2.6),
                 colour(alpha_hold([0.75, 0.86, 1.0], 0.35, 0.2, 0.5)), spin(0, 360, -40, 40),
                 SMOKE_EARLY, board('fire-smoke', blend='alpha', soft=1.0))
    sigh_glow = layer('sigh-glow', 'Cold sigh glow', stream(14, 0.3, 0.1), life(0.9, 1.3),
                      shape('disc', 0.5, radius=0.8), launch('outward', 3.0, 5.5), physics(0.4, 2.0),
                      size([(0, 0.4), (1, 1.5)], 1.6, 2.6),
                      colour(hold([0.35, 0.55, 1.0], 0.2, 0.45), 0.15, 0.22, (0, 0.1, 0.2)), spin(0, 360, -40, 40),
                      SMOKE_EARLY, board('fire-smoke', soft=1.0))
    flies = layer('flies', 'Startled fireflies', stream(14, 0.5, 0.15), life(1.0, 1.35),
                  shape('sphere', 0.8, radius=0.5), launch('cone', 3.5, 6.5, angle=70),
                  physics(1.2, 0.9), turbulence(5.0, 1.2, 1.5),
                  size(TWINKLE, 0.5, 0.8), colour(FIREFLY, 4.0, 9.0, (0, 0.25, 1.8)),
                  emit('fly', 'birth'), board('pin-dot'))
    flies_glow = layer('flies-glow', 'Firefly glow', event('flies', 'fly'), life(1.4),
                       ('shape', {'shape': 'point', 'offset': [0, 0, 0], 'follow': 'parent'}),
                       size(TWINKLE, 1.6, 2.4),
                       colour([(0, NONE), (0.15, [0.4, 1.2, 1.1, 1]), (0.7, [0.2, 0.7, 0.8, 1]), (1, NONE)], 0.9, 1.4,
                              (0, 0.2, 0.6)), board('soft-dot-tight'))
    return effect('effect.scene.glass-road.tunnel-opens', 'Tunnel opens',
                  'Rubble bursting off an old tunnel: dust, pebbles, a cold breath, fireflies startled out.', 60,
                  [breath, roll, dust, sigh, sigh_glow, pebbles, grit, flies_glow, flies], looping=False)


def splinters(id, name, count, y, radius, lo, hi, angle, start=0.0):
    """Timber splinters: thin alpha streaks spinning out and falling."""
    return layer(id, name, burst(count, start), life(0.8, 1.3), shape('sphere', y, radius=radius),
                 launch('cone', lo, hi, angle=angle), physics(-20.0, 0.4), bounce(0.25, 0.6),
                 size([(0, 1.0), (1, 1.0)], 0.11, 0.17, stretch=0.12),
                 colour([(0, TIMBER + [1]), (0.85, TIMBER + [1]), (1, TIMBER + [0])], 0.8, 1.3),
                 CHUNKS, board(VFX + 'chunk', blend='alpha', facing='velocity'))


def cart_spill():
    """A beetle supply cart broken in an ambush (1.5 s): glass jars shattering, violet liquid
    splashing out that glows and fades, amber crates bursting."""
    flash = layer('flash', 'Violet flash', burst(1), life(0.3), shape('point', 1.2),
                  size([(0, 0.3), (0.15, 1.0), (1, 0.8)], 6.0, 6.0),
                  colour(SUBSTANCE_HOT, 0.5, 0.5, (0, 0.2, 1.4)), spin(), board('burst-flash'))
    puddle = layer('puddle', 'Spilled glow', burst(1, 0.08), life(1.4), shape('point', GROUND),
                   size([(0, 0.3), (0.2, 1.0), (1, 1.1)], 8.0, 8.0),
                   colour([(0, NONE), (0.15, [0.6, 0.32, 1.45, 1]), (0.5, [0.35, 0.14, 1.0, 1]), (1, NONE)],
                          0.6, 0.6, (0, 0.2, 0.4)), ground('soft-dot-wide'))
    stain = layer('stain', 'Spilled liquid', burst(3, 0.08), life(1.3, 1.5), shape('disc', GROUND + 0.04, radius=1.0),
                  size([(0, 0.3), (0.2, 1.0), (1, 1.05)], 2.0, 3.4),
                  colour([(0, NONE), (0.12, [0.9, 0.65, 1.6, 1]), (0.5, [0.45, 0.2, 1.2, 0.8]), (1, NONE)],
                         0.5, 0.7, (0, 0.2, 0.6)), spin(), ground('asset.effects.ants.liquid-splash'))
    splash = layer('splash', 'Splash', burst(3, 0.03), life(0.45, 0.6), shape('sphere', 1.0, radius=0.4),
                   size([(0, 0.3), (0.25, 1.0), (1, 1.1)], 2.4, 3.4),
                   colour(SUBSTANCE_HOT, 0.7, 1.0, (0, 0.2, 1.4)), spin(), board('asset.effects.ants.liquid-splash'))
    drops = layer('drops', 'Liquid drops', stream(220, 0.15), life(0.5, 0.9), shape('sphere', 1.0, radius=0.4),
                  launch('cone', 3.0, 7.5, angle=65), physics(-16.0, 0.3), bounce(0.0, 1.0, 'die'),
                  size([(0, 1.0), (1, 0.6)], 0.12, 0.24, stretch=0.04),
                  colour(SUBSTANCE_HOT, 1.5, 4.0, (0, 0.2, 1.8)),
                  emit('plink', 'death', chance=0.3), board('pin-dot', facing='velocity'))
    plinks = layer('plinks', 'Drops landing', event('drops', 'plink'), life(0.35, 0.5), shape('point', 0.15),
                   size([(0, 0.4), (1, 1.6)], 0.8, 1.2),
                   colour([(0, NONE), (0.1, [0.8, 0.55, 1.6, 1]), (1, NONE)], 0.6, 0.9, (0, 0.2, 0.8)), spin(),
                   ground('ring-clean'))
    shards = layer('shards', 'Glass shards', burst(26, 0.0), life(0.8, 1.4), shape('sphere', 1.2, radius=0.5),
                   launch('outward', 4.0, 9.0), physics(-18.0, 0.4), bounce(0.3, 0.6),
                   size([(0, 1.0), (1, 0.9)], 0.3, 0.6),
                   colour([(0, NONE), (0.03, [1.2, 1.1, 1.6, 1]), (0.4, [0.6, 0.5, 1.2, 0.8]), (1, [0.2, 0.15, 0.5, 0])],
                          1.0, 2.5, (0, 0.1, 0.8)),
                   spin(0, 360, -900, 900), board(BEETLES + 'shard'))
    glints = layer('glints', 'Glass glints', stream(30, 0.6), life(0.15, 0.3),
                   ('shape', {'shape': 'cylinder', 'radius': 3.0, 'height': 1.2, 'offset': [0, 0.2, 0]}),
                   size(TWINKLE, 0.4, 0.8), colour(SUBSTANCE_HOT, 1.2, 3.0, (0, 0.1, 1.5)), spin(),
                   board('star-glint'))
    amber = layer('amber', 'Amber chunks', burst(14, 0.04), life(0.9, 1.3), shape('sphere', 0.9, radius=0.6),
                  launch('cone', 4.0, 8.0, angle=60), physics(-20.0, 0.3), bounce(0.3, 0.5),
                  size([(0, 1.0), (1, 1.0)], 0.3, 0.55),
                  colour([(0, [1.0, 0.55, 0.12, 1]), (0.85, [0.8, 0.42, 0.08, 1]), (1, [0.8, 0.42, 0.08, 0])], 1.0, 1.4),
                  spin(0, 360, -800, 800), CHUNKS, board(VFX + 'chunk', blend='alpha'))
    amber_glow = layer('amber-glow', 'Amber gleam', burst(14, 0.04), life(0.6, 0.9), shape('sphere', 0.9, radius=0.6),
                       launch('cone', 4.0, 8.0, angle=60), physics(-20.0, 0.3), bounce(0.3, 0.5),
                       size([(0, 1.0), (1, 0.6)], 0.5, 0.8),
                       colour([(0, NONE), (0.05, [1.4, 0.8, 0.25, 1]), (1, NONE)], 0.6, 1.0, (0, 0.15, 0.6)),
                       board('soft-dot-tight'))
    wood = splinters('splinters', 'Crate splinters', 30, 0.9, 0.6, 4.0, 9.0, 65, 0.04)
    dust = layer('dust', 'Dust', burst(9, 0.02), life(0.8, 1.2), shape('disc', 0.6, radius=1.2),
                 launch('outward', 2.0, 4.5), physics(0.3, 2.4),
                 size([(0, 0.4), (0.3, 1.0), (1, 1.5)], 2.0, 3.0),
                 colour([(0, DUST + [0]), (0.1, DUST + [0.55]), (1, DUST + [0])]),
                 spin(0, 360, -60, 60), PUFFS, board('asset.effects.vfx.puff', blend='alpha', soft=0.5))
    wisps = layer('wisps', 'Violet vapour', stream(10, 0.8, 0.15), life(0.8, 1.2), shape('disc', 0.4, radius=1.4),
                  launch('up', 0.6, 1.2), physics(0.3, 0.6), turbulence(0.6, 1.5, 0.5),
                  size([(0, 0.4), (1, 1.3)], 1.4, 2.2),
                  colour(hold([0.5, 0.28, 1.25], 0.25, 0.5), 0.3, 0.45, (0, 0.2, 0.3)),
                  spin(0, 360, -40, 40), SMOKE, board('fire-smoke', soft=1.0))
    motes = layer('motes', 'Escaping motes', stream(24, 0.9, 0.2), life(0.7, 1.1),
                  shape('disc', 0.4, radius=1.8), launch('up', 0.6, 1.6), physics(0.4, 0.8),
                  size(TWINKLE, 0.16, 0.3), colour(SUBSTANCE, 2.0, 5.0, (0, 0.2, 1.4)), board('asset.effects.vfx.mote'))
    return effect('effect.scene.glass-road.cart-spill', 'Cart spill',
                  'Glass jars shattering, violet liquid splashing and glowing out, amber crates bursting.', 60,
                  [puddle, stain, dust, splash, flash, drops, plinks, shards, glints, wood, amber, amber_glow, wisps,
                   motes],
                  [light('light', '#8a5cff', 9.0, 1.2, 7.0, ticks=60, sustain=False,
                         over=[(0, 1.0), (0.15, 0.8), (0.6, 0.35), (1, 0.0)])],
                  looping=False)


def gate_breaks():
    """The station's timber gate broken through (1.5 s): splinters and planks, dust, a few
    violet sparks from its brass fittings."""
    thump = layer('thump', 'Thump ring', burst(1), life(0.6), shape('point', GROUND + 0.1),
                  size([(0, 1.0), (0.5, 4.0), (1, 5.0)], 2.2, 2.2),
                  colour([(0, DUST + [0]), (0.08, DUST + [0.35]), (1, DUST + [0])]), spin(),
                  ground('asset.effects.vfx.blast-ring', blend='alpha'))
    dust = layer('dust', 'Dust wall', stream(70, 0.25), life(1.0, 1.5), shape('disc', 0.8, radius=2.6),
                 launch('outward', 2.5, 6.0), physics(0.4, 2.2),
                 size([(0, 0.35), (0.25, 1.0), (1, 1.6)], 2.4, 4.0),
                 colour([(0, DUST + [0]), (0.08, DUST + [0.8]), (0.5, DUST + [0.45]), (1, DUST + [0])], 0.9, 1.1),
                 spin(0, 360, -60, 60), PUFFS, board('asset.effects.vfx.puff', blend='alpha', soft=0.5))
    billow = layer('billow', 'Billows', burst(10, 0.05), life(1.2, 1.5), shape('disc', 1.2, radius=2.0),
                   launch('up', 1.0, 2.5), physics(0.2, 1.4),
                   size([(0, 0.4), (1, 1.6)], 3.0, 4.5),
                   colour([(0, DUST + [0]), (0.12, DUST + [0.55]), (1, DUST + [0])]),
                   spin(0, 360, -30, 30), SMOKE_EARLY, board('fire-smoke', blend='alpha', soft=1.0))
    wood = splinters('splinters', 'Splinters', 60, 1.8, 2.0, 6.0, 13.0, 75)
    planks = layer('planks', 'Planks', burst(10), life(1.0, 1.4), shape('sphere', 2.0, radius=1.8),
                   launch('cone', 4.0, 8.0, angle=60), physics(-20.0, 0.3), bounce(0.2, 0.7),
                   size([(0, 1.0), (1, 1.0)], 0.35, 0.55, stretch=0.16),
                   colour([(0, TIMBER + [1]), (0.85, TIMBER + [1]), (1, TIMBER + [0])], 0.7, 1.1),
                   CHUNKS, board(VFX + 'chunk', blend='alpha', facing='velocity'))
    chips = layer('chips', 'Chips', burst(18), life(0.9, 1.3), shape('sphere', 1.6, radius=1.8),
                  launch('outward', 4.0, 9.0), physics(-20.0, 0.4), bounce(0.25, 0.6),
                  size([(0, 1.0), (1, 1.0)], 0.25, 0.45),
                  colour([(0, TIMBER + [1]), (0.85, TIMBER + [1]), (1, TIMBER + [0])], 0.8, 1.2),
                  spin(0, 360, -1100, 1100), CHUNKS, board(VFX + 'chunk', blend='alpha'))
    sparks = layer('sparks', 'Fitting sparks', burst(36, 0.02), life(0.35, 0.8),
                   ('shape', {'shape': 'cylinder', 'radius': 2.4, 'inner': 0.6, 'height': 2.6, 'offset': [0, 0.8, 0]}),
                   launch('random', 3.0, 8.0), physics(-14.0, 0.6),
                   size([(0, 1.0), (1, 0.4)], 0.08, 0.14, stretch=0.04),
                   colour(SPARK, 2.0, 5.0, (0, 0.2, 2.5)), board(BEETLES + 'spark', facing='velocity'))
    pops = layer('pops', 'Fitting pops', burst(5, 0.0), life(0.12, 0.22),
                 ('shape', {'shape': 'cylinder', 'radius': 2.4, 'inner': 0.6, 'height': 2.6, 'offset': [0, 0.8, 0]}),
                 size([(0, 0.4), (0.2, 1.0), (1, 0.6)], 1.0, 1.6),
                 colour([(0, NONE), (0.1, [1.3, 1.1, 1.8, 1]), (1, NONE)], 0.8, 1.2, (0, 0.15, 1.6)), spin(),
                 board(BEETLES + 'lightning'))
    brass = layer('brass', 'Brass glints', burst(8, 0.0), life(0.25, 0.45),
                  ('shape', {'shape': 'cylinder', 'radius': 2.4, 'height': 2.6, 'offset': [0, 0.6, 0]}),
                  size(TWINKLE, 0.6, 1.0), colour(BRASS, 1.0, 2.5, (0, 0.1, 1.2)), spin(), board('star-glint'))
    return effect('effect.scene.glass-road.gate-breaks', 'Gate breaks',
                  'A timber gate bursting: splinters and planks, a wall of dust, violet sparks off its brass.', 60,
                  [thump, billow, dust, planks, chips, wood, sparks, pops, brass], looping=False)


ENVIRONMENT = [glass_hum, arc_crackle, substance_mist, river_mist, beacon, condenser_glow]
SCENES = [condenser_wakes, tunnel_opens, cart_spill, gate_breaks]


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
        write(os.path.join(ROOT, 'base', 'effects', 'scenes', 'glass-road'), make())
