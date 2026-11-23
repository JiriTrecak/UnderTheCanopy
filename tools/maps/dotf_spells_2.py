"""Six of Defense of the Forest's forest heroes (2026-11-22): Silkbow, Veil Wasp, Groundbreaker,
Titan Horn, Stormfly and Undertow. Writes each hero's four abilities, their effects (D113/D115
authoring nodes), the hero's words and its kit for tools/maps/defense_of_the_forest.py:

    python3 tools/maps/dotf_spells_2.py

then run the map's content step (it reads the kits). Numbers are Dota 2's (7.x) in our units:
a cell is 70 of Dota's units, a second 40 ticks. Effects are in our palette: cold blue-white
frost, violet venom and storm, orange earth fire, gold for blessings, steel-white for blows,
deep blue water.
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, 'tools', 'effects'))
from showcase import keys, layer, burst, stream, life, at, size, colour, spin, FLIP, HOT, HOT_FAST, EMBER, GOLD, TWINKLE  # noqa: E402

PACKAGE = os.path.join(ROOT, 'base', 'maps', 'skirmish', 'defense-of-the-forest.utcm')
KITS = os.path.join(HERE, 'dotf_heroes')
R = 70.0
T = 40


def cells(units):
    """Whole cells (ability ranges and radii are integers)."""
    return round(units / R)


def fcells(units):
    return round(units / R, 1)


def ticks(seconds):
    return round(seconds * T)


# ---------------------------------------------------------------------------------------
# Effects

FX = 'asset.effects.fx.'
LIGHTNING = 'asset.effects.beetles.lightning'
SPLASH = 'asset.effects.ants.liquid-splash'
EARTH = 'asset.effects.ants.earth-burst'
SLASH = 'asset.effects.ants.slash'
CHUNK = 'asset.effects.vfx.chunk'
PUFF = 'asset.effects.vfx.puff'
BOLT = 'asset.effects.vfx.bolt'
WAKE = 'asset.effects.vfx.wake'
MOTE = 'asset.effects.vfx.mote'

Z = [0, 0, 0, 0]
FROST = [(0, Z), (0.1, [1.3, 1.7, 2.2, 1]), (0.5, [0.5, 0.9, 1.8, 0.8]), (1, [0.1, 0.25, 0.7, 0])]
FROST_FAST = [(0, Z), (0.06, [2.2, 2.5, 2.8, 1]), (0.3, [0.8, 1.3, 2.2, 0.8]), (1, [0.1, 0.3, 0.9, 0])]
SILK = [(0, Z), (0.12, [1.5, 1.5, 1.65, 0.9]), (0.6, [0.9, 0.9, 1.15, 0.5]), (1, [0.4, 0.4, 0.6, 0])]
VENOM = [(0, Z), (0.12, [1.2, 0.55, 1.8, 1]), (0.5, [0.6, 0.2, 1.3, 0.8]), (1, [0.2, 0.03, 0.5, 0])]
VENOM_FAST = [(0, Z), (0.06, [2.0, 1.5, 2.6, 1]), (0.3, [0.9, 0.35, 1.7, 0.8]), (1, [0.2, 0.03, 0.5, 0])]
WHITE_FAST = [(0, Z), (0.05, [3.0, 3.0, 3.1, 1]), (0.3, [1.6, 1.5, 1.9, 0.8]), (1, [0.3, 0.2, 0.6, 0])]
CRIMSON = [(0, Z), (0.06, [2.4, 0.35, 0.25, 1]), (0.35, [1.3, 0.04, 0.05, 0.85]), (1, [0.3, 0.0, 0.01, 0])]
BLOOD = [(0, [0.5, 0.03, 0.03, 0]), (0.08, [0.42, 0.02, 0.03, 0.95]), (0.7, [0.25, 0.01, 0.02, 0.8]), (1, [0.15, 0.0, 0.01, 0])]
STEEL = [(0, Z), (0.08, [2.0, 2.1, 2.4, 1]), (0.4, [1.0, 1.1, 1.5, 0.8]), (1, [0.3, 0.35, 0.6, 0])]
STORM = [(0, Z), (0.05, [2.6, 2.6, 3.2, 1]), (0.3, [1.2, 1.0, 2.4, 0.9]), (1, [0.25, 0.1, 0.9, 0])]
STORM_SOFT = [(0, Z), (0.2, [0.7, 0.6, 1.5, 1]), (0.6, [0.4, 0.3, 1.1, 0.7]), (1, [0.1, 0.05, 0.4, 0])]
WATER = [(0, Z), (0.1, [0.75, 1.25, 1.9, 1]), (0.5, [0.25, 0.6, 1.3, 0.8]), (1, [0.05, 0.2, 0.6, 0])]
FOAM = [(0, [0.9, 0.95, 1.0, 0]), (0.1, [0.85, 0.93, 1.0, 0.9]), (0.6, [0.7, 0.82, 0.95, 0.6]), (1, [0.6, 0.75, 0.9, 0])]
DEEP = [(0, [0.15, 0.35, 0.7, 0]), (0.1, [0.2, 0.45, 0.85, 0.85]), (0.7, [0.12, 0.3, 0.6, 0.6]), (1, [0.08, 0.2, 0.45, 0])]
DUST = [(0, [0.5, 0.45, 0.4, 0]), (0.15, [0.46, 0.42, 0.38, 0.6]), (1, [0.32, 0.3, 0.28, 0])]
MUD = [(0, [0.3, 0.24, 0.18, 0]), (0.1, [0.28, 0.22, 0.17, 0.9]), (1, [0.2, 0.16, 0.12, 0])]
SHADE = [(0, [0.02, 0.02, 0.05, 0]), (0.15, [0.02, 0.02, 0.05, 0.55]), (0.7, [0.02, 0.02, 0.05, 0.4]), (1, [0.02, 0.02, 0.05, 0])]
SMOKE_V = [(0, [0.12, 0.06, 0.2, 0]), (0.2, [0.1, 0.05, 0.18, 0.55]), (1, [0.06, 0.03, 0.1, 0])]
GOLD_HOT = [(0, Z), (0.08, [2.2, 1.7, 0.9, 1]), (0.35, [1.6, 0.95, 0.25, 0.85]), (1, [0.6, 0.15, 0.0, 0])]
FURY = [(0, Z), (0.1, [2.2, 0.9, 0.35, 1]), (0.45, [1.5, 0.3, 0.06, 0.8]), (1, [0.4, 0.03, 0.0, 0])]
FIRE_IN = [(0, [1, 0.9, 0.85, 0]), (0.2, [1, 0.9, 0.85, 1]), (0.7, [1, 0.8, 0.7, 1]), (1, [1, 0.7, 0.6, 0])]
FIRE_LOOP = ('flipbook', {'play': 'rate', 'fps': 30, 'start': 'random'})
CHUNKS = ('flipbook', {'columns': 2, 'rows': 2, 'last': 3, 'play': 'random'})
SMOKE_FLIP = ('flipbook', {'first': 14, 'last': 63})


def hold(c, a=0.12, b=0.85):
    return [(0, Z), (a, c), (b, c), (1, Z)]


def tex(name):
    return name if name.startswith('asset.') else FX + name


def board(texture, **more):
    return ('billboard', dict({'texture': tex(texture)}, **more))


def ground(texture, soft=0.4, **more):
    return board(texture, facing='ground', soft=soft, **more)


def shape(kind, **more):
    return ('shape', dict({'shape': kind}, **more))


def launch(direction, lo, hi, **more):
    return ('launch', dict({'direction': direction, 'speed': [lo, hi]}, **more))


def physics(gravity=0.0, drag=0.0):
    return ('physics', {'gravity': [0, gravity, 0], 'drag': drag})


def ends(spawner, fade=0.3):
    """A spawner that fades out with the effect."""
    kind, s = spawner
    return (kind, dict(s, ends='effect', fade=fade))


def L(id, name, *chain, values=(), **fields):
    out = layer(id, name, *chain, values=values)
    out.update(fields)
    return out


# Reusable layers -------------------------------------------------------------------------

def flash(id, grad, width, y=1.5, secs=0.3, texture='burst-flash', boost=3.0, t=0.0, **f):
    return L(id, 'Flash', burst(1, t), life(secs), at(y), size([(0, 0.3), (0.15, 1.0), (1, 0.6)], width, width),
             colour(grad, shift=(0, 0.1, boost)), spin(), board(texture), **f)


def ring(id, grad, r0, r1, secs=0.45, y=0.35, texture='ring-clean', boost=2.5, t=0.0, count=1, **f):
    return L(id, 'Ring', burst(count, t), life(secs), at(y), size([(0, r0 / r1), (0.35, 0.8), (1, 1.0)], r1 * 2, r1 * 2),
             colour(grad, shift=(0, 0.2, boost)), spin(), ground(texture), **f)


def pool(id, grad, width, secs=0.8, y=0.3, lo=0.3, hi=0.5, t=0.0, **f):
    return L(id, 'Ground glow', burst(1, t), life(secs), at(y), size([(0, 0.6), (0.2, 1.0), (1, 1.05)], width, width),
             colour(grad, lo, hi), ground('soft-disc'), **f)


def shadow(id, width, secs=1.0, y=0.12, t=0.0, **f):
    return L(id, 'Darkened ground', burst(1, t), life(secs), at(y), size([(0, 0.6), (0.2, 1.0), (1, 1.05)], width, width),
             colour(SHADE), ground('ground-scorch', soft=0.0, blend='alpha'), **f)


def sparks(id, grad, n, lo, hi, y=1.0, secs=(0.3, 0.7), gravity=-14.0, drag=2.0, w=0.5, stretch=0.05, radius=0.4,
           bright=(1.0, 4.0), t=0.0, **f):
    return L(id, 'Sparks', burst(n, t), life(*secs), at(y, 'sphere', radius=radius, fill='surface'),
             launch('outward', lo, hi), physics(gravity, drag),
             size([(0, 0.4), (0.06, 1.0), (1, 0.0)], w * 0.6, w, stretch=stretch),
             colour(grad, bright[0], bright[1], (0, 0.2, 3.0)), board('pin-dot', facing='velocity'), **f)


def glints(id, grad, n, radius, y=1.5, secs=(0.6, 1.2), up=3.0, w=0.8, spread=0.6, t=0.0, orbit=(-90, 90), **f):
    return L(id, 'Glints', stream(n / spread, spread, t), life(*secs),
             shape('cylinder', radius=radius, inner=0.3, height=y, offset=[0, 0.3, 0]),
             launch('up', 0.5, up), physics(1.5, 1.0), ('orbit', {'speed': list(orbit)}),
             size(TWINKLE, w * 0.4, w), colour(grad, 1.0, 4.0, (0, 0.2, 2.0)), spin(), board('star-glint'), **f)


def debris(id, n, lo, hi, y=0.8, radius=0.8, secs=(0.8, 1.4), w=0.55, grad=None, t=0.0, **f):
    g = grad or [(0, [0.32, 0.27, 0.22, 1]), (0.8, [0.26, 0.22, 0.18, 1]), (1, [0.2, 0.17, 0.14, 0])]
    return L(id, 'Debris', burst(n, t), life(*secs), at(y, 'sphere', radius=radius, fill='surface'),
             launch('cone', lo, hi, angle=55), physics(-30, 0.3), ('bounce', {'restitution': 0.3, 'friction': 0.6}),
             size([(0, 1.0), (1, 0.8)], w * 0.6, w), colour(g), spin(0, 360, -600, 600), CHUNKS,
             board(CHUNK, blend='alpha'), **f)


def dust(id, n, radius, lo, hi, secs=(0.8, 1.3), w=(2.5, 5.0), grad=DUST, y=0.4, t=0.0, **f):
    return L(id, 'Dust', burst(n, t), life(*secs), shape('ring', radius=radius, height=0.3, offset=[0, y, 0]),
             launch('outward', lo, hi), physics(1.0, 2.5), size([(0, w[0]), (1, w[1])]), spin(0, 360, -40, 40),
             SMOKE_FLIP, colour(grad), board('fire-smoke', blend='alpha', soft=1.0), **f)


def rays(id, grad, rate, secs_on, radius, speed, length=0.1, w=(0.8, 1.6), t=0.0, **f):
    return L(id, 'Rays', stream(rate, secs_on, t), life(0.3, 0.55),
             shape('cylinder', radius=radius, inner=0.3, height=0.3, offset=[0, 0.3, 0]),
             launch('up', speed * 0.6, speed), physics(10, 0),
             size([(0, 1.0), (1, 0.4)], w[0], w[1], stretch=length), colour(grad, 0.6, 1.6, (0, 0.1, 2.0)),
             board('soft-beam-thin', facing='velocity'), **f)


def light(id, colour_hex, reach, height, intensity, dur=12, start=0, flicker=False):
    lay = {'id': id, 'enabled': True, 'shape': 'light', 'colour': colour_hex, 'accent': colour_hex,
           'durationTicks': dur, 'count': 1, 'size': reach, 'height': height, 'intensity': intensity,
           'startTick': start}
    if flicker:
        lay['sustain'] = True
        lay['motion'] = {'opacity': {'periodTicks': 5, 'min': 0.6, 'max': 1.0, 'easing': 'sine'}}
    return lay


def sound(asset, volume=0.8, pitch=1.0, start=0, dur=40):
    return {'id': 'sound', 'enabled': True, 'startTick': start, 'shape': 'sound',
            'sound': {'asset': asset, 'role': 'audio', 'index': 1, 'volume': volume, 'pitch': pitch, 'loop': False,
                      'fadeInTicks': 0, 'fadeOutTicks': 4, 'referenceDistance': 8, 'maxDistance': 60},
            'colour': '#ffffff', 'accent': '#ffffff', 'durationTicks': dur, 'count': 1, 'size': 0.5, 'height': 0}


def hop_beam(id, colour_hex, accent, width, forks, dur=9, intensity=2.4, blend='normal'):
    return {'id': id, 'enabled': True, 'shape': 'beam', 'colour': colour_hex, 'accent': accent, 'durationTicks': dur,
            'count': 1, 'size': width, 'height': 1.2, 'blend': blend,
            'texture': {'asset': BOLT, 'role': 'image', 'index': 1}, 'spread': 0.4, 'forks': forks, 'intensity': intensity}


EFFECTS = {}


def effect(hero, name, title, description, duration, graphs, legacy=(), loop=False):
    eid = f'effect.lanes.{hero}.{name}'
    EFFECTS[eid] = (f'effects/heroes/{hero}/{name}.json',
                    {'id': eid, 'name': title, 'description': description, 'durationTicks': duration,
                     'loop': loop, 'layers': list(legacy), 'graphs': graphs})
    return eid


# Common status looks: Defense of the Forest's shared stun and silence marks (effects/items).
STUNNED = 'effect.lanes.fx.stun-gold'
SILENCED = 'effect.lanes.fx.silence-steel'


def lightning_strike(id, grad, height, width, secs=0.35, rate=26, t=0.0, **f):
    """A bolt from the sky: flickering lightning sprites thrown up from the ground, drawn
    stretched along their flight from the sky down to where they stand."""
    return L(id, 'Bolt', stream(rate, secs, t), life(0.05, 0.07), at(0.2, 'disc', radius=0.4),
             launch('up', height / 0.06, height / 0.06), size([(0, 1.0), (1, 0.7)], width * 0.7, width, stretch=0.06),
             colour(grad, 1.0, 2.5, (0, 0.15, 3.0)), board(LIGHTNING, facing='velocity'), **f)


# ---------------------------------------------------------------------------------------
# Silkbow

def silkbow_effects():
    h = 'silkbow'
    e = {}
    e['chill-cast'] = effect(h, 'chill-cast', 'Chill dart loosed', 'A puff of frost at the bow.', 20, [
        flash('flash', FROST_FAST, 2.2, y=2.2, secs=0.2, texture='star-glint', boost=2.5),
        L('mist', 'Frost mist', burst(8), life(0.35, 0.6), at(2.0, 'sphere', radius=0.4), launch('outward', 1, 3), physics(0, 2),
          size([(0, 0.6), (1, 1.6)], 0.8, 1.2), colour(FROST, 0.4, 0.8, (0, 0.1, 0.8)), spin(), board('soft-dot-wide')),
    ], [sound('asset.audio.combat.pierce-2', 0.5, 1.3)])
    e['chill-hit'] = effect(h, 'chill-hit', 'Chill dart hit', 'Frost shatters where the dart lands.', 30, [
        flash('flash', FROST_FAST, 3.0, y=1.6, secs=0.22, boost=3.0),
        ring('ring', FROST_FAST, 0.4, 2.2, secs=0.35, texture='ring-thick'),
        sparks('shards', FROST_FAST, 16, 5, 9, y=1.5, secs=(0.25, 0.55), gravity=-16, w=0.35),
        L('mist', 'Frost mist', burst(6), life(0.5, 0.8), at(0.6, 'disc', radius=0.8), launch('outward', 0.5, 1.5),
          physics(0.5, 1.5), size([(0, 1.0), (1, 2.0)], 1.0, 1.6), colour(FROST, 0.3, 0.6), spin(), board('soft-dot-wide')),
    ], [sound('asset.audio.spells.frost-impact', 0.35, 1.4)])
    e['chilled'] = effect(h, 'chilled', 'Chilled', 'Frost clings to a slowed foe.', 40, [
        L('rime', 'Rime ring', ends(stream(3)), life(0.7), at(0.3), size([(0, 0.6), (0.1, 1.0), (1, 1.0)], 2.6, 2.6),
          colour(hold([0.5, 0.85, 1.6, 0.9], 0.3, 0.7), shift=(0, 0.2, 1.0)), spin(0, 360, 30, 30), ground('ring-wispy')),
        L('fall', 'Falling frost', ends(stream(14)), life(0.6, 1.0), shape('cylinder', radius=0.9, height=0.5, offset=[0, 2.6, 0]),
          launch('up', -1.5, -0.5), physics(-1.0, 0.5), size(TWINKLE, 0.7, 1.1), colour(FROST, 2.0, 4.0, (0, 0.2, 1.8)),
          spin(), board('star-glint')),
        L('breath', 'Cold breath', ends(stream(4)), life(0.8, 1.2), at(0.5, 'disc', radius=0.7), launch('up', 0.2, 0.6),
          size([(0, 0.8), (1, 1.8)], 2.0, 2.8), colour(FROST, 0.4, 0.7, (0, 0.1, 0.5)), spin(), board('soft-dot-wide')),
    ], loop=True)
    e['gust-cast'] = effect(h, 'gust-cast', 'Web Gust cast', 'Silk bursts from her hands.', 30, [
        flash('flash', SILK, 4.0, y=2.0, secs=0.25, boost=2.0),
        L('strands', 'Silk strands', burst(24), life(0.3, 0.6), at(2.0, 'sphere', radius=0.5, fill='surface'),
          launch('outward', 6, 12), physics(-2, 3), size([(0, 0.3), (0.1, 1.0), (1, 0.2)], 0.25, 0.4, stretch=0.12),
          colour(SILK, 1.0, 2.0, (0, 0.0, 1.5)), board('soft-beam-thin', facing='velocity')),
    ], [sound('asset.audio.combat.magic-2', 0.5, 1.4)])
    e['gust-wave'] = effect(h, 'gust-wave', 'Web Gust wave', 'A wide wave of silk and wind rolling forward.', 40, [
        L('veil', 'Silk veil', stream(55), life(0.35, 0.55), shape('disc', radius=1.6, offset=[0, 1.0, 0]),
          launch('up', 0.3, 1.0), physics(0, 1.0), size([(0, 0.5), (0.2, 1.0), (1, 1.4)], 2.2, 3.4),
          colour(SILK, 0.35, 0.7, (0, 0.0, 0.5)), spin(0, 360, -90, 90), board('ring-wispy', soft=1.0)),
        L('strands', 'Strands', stream(90), life(0.2, 0.4), shape('disc', radius=1.8, offset=[0, 0.9, 0]),
          launch('random', 2, 5), physics(0, 2), size([(0, 0.4), (0.15, 1.0), (1, 0.0)], 0.2, 0.35, stretch=0.1),
          colour(SILK, 1.0, 2.5, (0, 0.0, 1.8)), board('soft-beam-thin', facing='velocity')),
        L('glints', 'Glints', stream(40), life(0.4, 0.8), shape('disc', radius=1.8, offset=[0, 1.4, 0]),
          launch('up', 0.5, 2), physics(1, 1), size(TWINKLE, 0.3, 0.7), colour(FROST, 1.0, 3.0, (0, 0.1, 1.5)), spin(),
          board('star-glint')),
        L('shadow', 'Shadow', stream(20), life(0.35, 0.5), shape('disc', radius=0.8, offset=[0, 0.1, 0]),
          size([(0, 0.6), (0.3, 1.0), (1, 1.0)], 3.2, 4.0), colour(SHADE, 0.6, 0.8), ground('ground-scorch', soft=0.0, blend='alpha')),
    ])
    e['gust-hit'] = effect(h, 'gust-hit', 'Web Gust hit', 'Silk wraps a foe as it is thrown back.', 30, [
        L('net', 'Silk net', burst(1), life(0.6), at(1.6), size([(0, 0.4), (0.2, 1.0), (1, 1.15)], 2.6, 2.6),
          colour([(0, Z), (0.1, [1.3, 1.3, 1.4, 0.9]), (1, [0.5, 0.5, 0.6, 0])], shift=(0, 0.0, 0.5)), spin(),
          board('asset.effects.ants.silk-net', blend='alpha')),
        sparks('fibres', SILK, 12, 3, 7, y=1.4, secs=(0.25, 0.5), gravity=-6, w=0.3, stretch=0.08),
    ], [sound('asset.audio.combat.blunt-1', 0.35, 1.4)])
    e['volley'] = effect(h, 'volley', 'Fan of Needles volley', 'A fan of needles flies at the aim.', 20, [
        L('needles', 'Needles', burst(9), life(0.32, 0.4), at(2.2),
          ('path', {'from': 'caster', 'fromOffset': [0, 2.2, 0], 'to': 'target', 'toOffset': [0, 0.8, 0], 'arc': 0.6},
           'path'),
          ('emit', {'when': 'distance', 'interval': 0.15}, 'trail'),
          size([(0, 1.0), (1, 1.0)], 1.1, 1.5), colour(FROST_FAST, 2.0, 3.5, (0, 0.2, 2.5)), board('star-glint'),
          values=(('spread', 'randomRange', {'min': [-3.5, 0, -3.5], 'max': [3.5, 0.5, 3.5]}, 3, 'toOffset'),)),
        L('streak', 'Streaks', ('spawner', {'mode': 'event', 'layer': 'needles', 'event': 'trail'}), life(0.12, 0.18),
          size([(0, 1.0), (1, 0.3)], 0.7, 0.9), colour(FROST, 1.5, 2.5, (0, 0.1, 1.8)), board('soft-dot-tight')),
        flash('bow', FROST_FAST, 2.0, y=2.2, secs=0.15, texture='star-glint', boost=2.0, anchor='source'),
    ], [sound('asset.audio.combat.pierce-1', 0.45, 1.2)])
    e['needle-hit'] = effect(h, 'needle-hit', 'Needle hit', 'A needle strikes, chipping frost.', 16, [
        flash('flash', FROST_FAST, 1.6, y=1.4, secs=0.15, texture='star-glint', boost=2.5),
        sparks('chips', FROST_FAST, 8, 3, 6, y=1.3, secs=(0.2, 0.4), w=0.25),
    ])
    e['hunt'] = effect(h, 'hunt', "Hunter's Eye", 'Cold glints circle the huntress while no hero is near.', 40, [
        L('eyes', 'Watching glints', ends(stream(10)), life(0.6, 1.0), shape('ring', radius=1.1, height=0.4, offset=[0, 2.6, 0]),
          ('orbit', {'speed': [120, 200]}), size(TWINKLE, 0.6, 1.0), colour(FROST, 2.0, 4.0, (0, 0.2, 1.8)), spin(),
          board('star-glint')),
        L('ring', 'Focus ring', ends(stream(3)), life(0.7), at(0.3), size([(0, 0.6), (0.1, 1.0), (1, 1.0)], 3.0, 3.0),
          colour(hold([0.4, 0.7, 1.4, 0.8], 0.3, 0.7), shift=(0, 0.2, 0.8)), spin(0, 360, -40, -40), ground('ring-clean')),
    ], loop=True)
    return e


# ---------------------------------------------------------------------------------------
# Veil Wasp

def veil_wasp_effects():
    h = 'veil-wasp'
    e = {}
    e['stinger-flight'] = effect(h, 'stinger-flight', 'Stinger in flight', 'A venom-dripping stinger spinning to its mark.', 80, [
        L('glow', 'Venom glow', stream(20), life(0.12, 0.2), at(0.0, follow='emitter'), size([(0, 1.0), (1, 1.0)], 3.4, 4.0),
          colour(VENOM, 0.9, 1.1, (0, 0.25, 1.6)), board('soft-dot-wide')),
        L('head', 'Stinger', stream(30), life(0.08, 0.12), at(0.0, follow='emitter'), size([(0, 1.0), (1, 1.3)], 2.6, 3.2),
          colour([(0, [1.8, 1.5, 2.1, 1]), (1, [1.0, 0.6, 1.5, 0])], shift=(0, 0.1, 2.0)), spin(0, 360, 900, 900),
          board('star-glint')),
        L('trail', 'Venom trail', stream(90), life(0.3, 0.42), at(0.0), size([(0, 1.0), (0.6, 0.7), (1, 0.0)], 1.3, 1.3),
          colour(VENOM, 1.4, 1.4, (0, 0.25, 1.6)), ('ribbon', {'texture': WAKE, 'blend': 'additive', 'tiling': 1.0})),
        L('drips', 'Venom drips', stream(30), life(0.4, 0.7), at(0.0, 'sphere', radius=0.15), launch('random', 0.2, 1.0),
          physics(-12, 0.5), size([(0, 0.3), (1, 0.15)], 0.9, 1.3), colour(VENOM, 1.0, 3.0, (0, 0.25, 1.8)), board('pin-dot')),
    ], [sound('asset.audio.combat.pierce-3', 0.5, 1.1)])
    e['stinger-hit'] = effect(h, 'stinger-hit', 'Stinger hit', 'Venom splashes from the wound.', 40, [
        flash('flash', VENOM_FAST, 4.6, y=1.6, secs=0.24, boost=3.0),
        L('splash', 'Venom splash', burst(2), life(0.45, 0.55), at(1.4), size([(0, 0.3), (0.2, 1.0), (1, 1.1)], 3.6, 4.4),
          colour(VENOM, 1.2, 1.5, (0, 0.25, 1.6)), spin(), board(SPLASH, blend='alpha')),
        ring('ring', VENOM_FAST, 0.4, 2.6, secs=0.35, texture='ring-thick', boost=2.5),
        sparks('drops', VENOM_FAST, 22, 5, 10, y=1.4, secs=(0.35, 0.7), gravity=-18, drag=1.0, w=0.45, stretch=0.04),
    ], [sound('asset.audio.combat.acid-2', 0.5)])
    e['stung'] = effect(h, 'stung', 'Venom slow', 'Violet venom drips from a slowed foe.', 40, [
        L('drips', 'Drips', ends(stream(10)), life(0.5, 0.8), shape('cylinder', radius=0.6, height=1.0, offset=[0, 1.6, 0]),
          launch('up', -0.5, 0), physics(-8, 0.3), size([(0, 0.3), (1, 0.2)], 1.6, 2.4), colour(VENOM, 1.5, 3.0, (0, 0.2, 1.5)),
          board('pin-dot')),
        L('puddle', 'Venom pool', ends(stream(3)), life(0.7), at(0.12), size([(0, 0.5), (0.15, 1.0), (1, 1.0)], 2.2, 2.2),
          colour(hold([0.6, 0.25, 1.0, 0.8], 0.3, 0.7), shift=(0, 0.2, 0.6)), ground('soft-disc')),
    ], loop=True)
    e['dart-out'] = effect(h, 'dart-out', 'Dart Strike vanish', 'She vanishes in a violet blur.', 30, [
        flash('flash', VENOM_FAST, 4.0, y=1.6, secs=0.2, texture='soft-dot-wide', boost=2.0),
        ring('ring', VENOM_FAST, 0.4, 2.4, secs=0.3, texture='ring-wispy', boost=2.0),
        L('smoke', 'Smoke', burst(10), life(0.4, 0.7), at(1.5, 'sphere', radius=0.8), launch('outward', 1.5, 3), physics(1, 2),
          size([(0, 1.5), (1, 3.0)]), spin(0, 360, -60, 60), SMOKE_FLIP, colour(SMOKE_V), board('fire-smoke', blend='alpha', soft=1.0)),
        L('streaks', 'Streaks', burst(20), life(0.15, 0.3), at(1.5, 'sphere', radius=0.5, fill='surface'), launch('outward', 14, 22),
          physics(0, 4), size([(0, 0.5), (0.1, 1.0), (1, 0.0)], 0.35, 0.6, stretch=0.06), colour(WHITE_FAST, 1, 2.5, (0, 0.1, 2.5)),
          board('soft-beam-thin', facing='velocity')),
    ], [sound('asset.audio.combat.magic-1', 0.45, 1.5)])
    e['dart-line'] = effect(h, 'dart-line', 'Dart Strike dash', 'A violet streak where she darted.', 20, [
        L('dart', 'Dart', burst(1), life(0.1), at(1.6),
          ('path', {'from': 'emitter', 'fromOffset': [0, 0, 0], 'to': 'target', 'toOffset': [0, 1.6, 0], 'arc': 0.0}),
          ('emit', {'when': 'distance', 'interval': 0.3}, 'streak'),
          size([(0, 1.0), (1, 1.0)], 2.0, 2.0), colour(WHITE_FAST, 1.5, 1.5, (0, 0.1, 2.0)), board('soft-dot-wide')),
        L('streak', 'Streak', ('spawner', {'mode': 'event', 'layer': 'dart', 'event': 'streak'}), life(0.25, 0.35),
          size([(0, 1.0), (1, 0.3)], 1.4, 1.8), colour(VENOM_FAST, 1.2, 1.8, (0, 0.25, 2.0)), board('soft-dot-wide')),
    ])
    e['dart-in'] = effect(h, 'dart-in', 'Dart Strike strike', 'She lands on her prey with a slash of light.', 30, [
        flash('flash', WHITE_FAST, 5.0, y=1.8, secs=0.22, boost=2.5),
        L('slash', 'Slash', burst(2), life(0.3, 0.36), at(1.8), size([(0, 0.5), (0.2, 1.0), (1, 1.1)], 5.5, 6.5),
          colour(VENOM_FAST, 1.0, 1.4, (0, 0.15, 2.5)), spin(0, 360), board(SLASH, blend='alpha')),
        ring('ring', VENOM_FAST, 0.5, 3.2, secs=0.35, texture='ring-thick', boost=2.5),
        sparks('sparks', WHITE_FAST, 22, 7, 13, y=1.6, w=0.4),
    ], [sound('asset.audio.combat.blade-2', 0.55, 1.2)])
    e['frenzy'] = effect(h, 'frenzy', 'Dart Strike frenzy', 'Swift streaks trail her blade.', 40, [
        L('streaks', 'Speed streaks', ends(stream(18)), life(0.15, 0.25), shape('cylinder', radius=0.7, height=1.5, offset=[0, 1.2, 0]),
          launch('up', 3, 6), size([(0, 0.5), (0.2, 1.0), (1, 0.0)], 0.5, 0.7, stretch=0.08),
          colour(WHITE_FAST, 0.7, 1.4, (0, 0.1, 1.2)), board('soft-beam-thin', facing='velocity')),
        L('motes', 'Motes', ends(stream(8)), life(0.4, 0.6), shape('sphere', radius=0.8, offset=[0, 1.5, 0]),
          ('orbit', {'speed': [300, 420]}), size(TWINKLE, 0.5, 0.8), colour(VENOM, 1.5, 3.0, (0, 0.2, 1.5)), board('pin-dot')),
    ], loop=True)
    e['haze-cast'] = effect(h, 'haze-cast', 'Haze cast', 'A veil of violet smoke swallows her.', 40, [
        L('smoke', 'Veil smoke', burst(16), life(0.7, 1.1), shape('cylinder', radius=1.2, height=2.5, offset=[0, 0.5, 0]),
          launch('outward', 0.5, 1.5), physics(1.0, 1.5), size([(0, 1.5), (1, 3.5)]), spin(0, 360, -50, 50), SMOKE_FLIP,
          colour(SMOKE_V), board('fire-smoke', blend='alpha', soft=1.0)),
        ring('ring', VENOM, 3.0, 0.5, secs=0.5, texture='ring-wispy', boost=1.5),
        glints('glints', VENOM, 24, 1.4, y=3.0, secs=(0.5, 0.9), spread=0.4),
    ], [sound('asset.audio.combat.magic-3', 0.5, 0.8)])
    e['veiled'] = effect(h, 'veiled', 'Haze', 'Wisps of violet haze drift off her.', 40, [
        L('wisps', 'Haze wisps', ends(stream(7), 0.5), life(0.9, 1.4), shape('cylinder', radius=0.8, height=2.0, offset=[0, 0.4, 0]),
          launch('up', 0.3, 0.9), physics(0.5, 1.0), ('turbulence', {'strength': 1.5, 'scale': 1.5, 'speed': 1.0}),
          size([(0, 0.8), (1, 2.0)], 1.2, 1.8), colour([(0, Z), (0.3, [0.75, 0.35, 1.4, 0.7]), (1, [0.15, 0.04, 0.4, 0])], 0.8, 1.4, (0, 0.2, 0.6)),
          spin(0, 360, -40, 40), board('soft-dot-wide')),
        L('glints', 'Glints', ends(stream(8)), life(0.6, 1.0), shape('cylinder', radius=0.9, height=2.2, offset=[0, 0.4, 0]),
          launch('up', 0.3, 1.0), size(TWINKLE, 0.5, 0.8), colour(VENOM, 1.5, 3.5, (0, 0.2, 1.8)), spin(), board('star-glint')),
    ], loop=True)
    e['evade'] = effect(h, 'evade', 'Haze evasion', 'The blow passes through a blur of her.', 20, [
        L('blur', 'Afterimage', burst(3), life(0.2, 0.35), at(1.6, 'sphere', radius=0.6), launch('random', 1, 3),
          size([(0, 1.0), (1, 1.6)], 1.6, 2.2), colour(VENOM, 0.6, 1.0, (0, 0.1, 0.8)), board('soft-dot-wide')),
        sparks('wisp', WHITE_FAST, 6, 4, 8, y=1.6, secs=(0.15, 0.3), w=0.25, stretch=0.06, gravity=0),
    ])
    e['death-sting'] = effect(h, 'death-sting', 'Death Sting', 'A killing stroke: a crimson burst and a spray of blood.', 70, [
        shadow('under', 8.0, secs=1.4),
        flash('flash', CRIMSON, 4.5, y=1.8, secs=0.22, boost=1.4),
        flash('star', WHITE_FAST, 5.0, y=1.8, secs=0.16, texture='star-glint', boost=2.5),
        L('slash', 'Slash', burst(3), life(0.35, 0.45), at(1.8, 'sphere', radius=0.6), size([(0, 0.4), (0.15, 1.0), (1, 1.15)], 7.0, 8.5),
          colour([(0, Z), (0.05, [2.6, 2.2, 2.2, 1]), (0.3, [1.8, 0.15, 0.1, 0.9]), (1, [0.4, 0, 0, 0])], 1.0, 1.5, (0, 0.3, 2.2)), spin(0, 360), board(SLASH, blend='alpha')),
        L('spike', 'Sting', burst(1), life(0.25), at(1.8), size([(0, 0.3), (0.1, 1.0), (1, 1.1)], 9.0, 9.0),
          colour(VENOM_FAST, 1.2, 1.2, (0, 0.2, 2.5)), spin(-20, 20), board('soft-beam-thin')),
        ring('ring', CRIMSON, 0.6, 5.0, secs=0.45, texture='ring-thick', boost=2.5),
        L('blood', 'Blood spray', burst(34), life(0.5, 0.9), at(1.6, 'sphere', radius=0.3), launch('outward', 6, 14),
          physics(-30, 0.6), ('bounce', {'restitution': 0.0, 'friction': 1.0}),
          size([(0, 0.6), (1, 0.4)], 0.4, 0.8, stretch=0.05), colour(BLOOD), board(MOTE, facing='velocity', blend='alpha')),
        L('splat', 'Blood splat', burst(1, 0.05), life(1.5), at(0.08), size([(0, 0.3), (0.12, 1.0), (1, 1.05)], 4.4, 4.4),
          colour([(0, [0.4, 0.02, 0.03, 0]), (0.08, [0.35, 0.02, 0.03, 0.85]), (0.75, [0.25, 0.01, 0.02, 0.7]), (1, [0.2, 0, 0, 0])]),
          spin(), board(SPLASH, facing='ground', blend='alpha')),
        sparks('sparks', CRIMSON, 44, 11, 20, y=1.8, secs=(0.3, 0.7), w=0.55, bright=(1, 5)),
    ], [light('light', '#ff3a2a', 11.0, 2.0, 24.0, dur=10), sound('asset.audio.combat.blade-4', 0.9, 0.8)])
    return e


# ---------------------------------------------------------------------------------------
# Groundbreaker

def groundbreaker_effects():
    h = 'groundbreaker'
    e = {}
    e['rift'] = effect(h, 'rift', 'Rift', 'The earth splits in a glowing line and hurls up rock.', 70, [
        L('crack', 'Glowing fissure', burst(28), life(1.6, 1.8),
          ('beam', {'amplitude': 0.35, 'waves': 3.0, 'speed': 0.0, 'jitter': 0.15}),
          ('emit', {'when': 'interval', 'interval': 0.05, 'rateCurve': keys((0, 1.0), (0.03, 1.0), (0.04, 0.0), (1, 0.0))}, 'spot'),
          size([(0, 0.4), (0.06, 1.0), (1, 0.9)], 2.2, 3.0),
          colour([(0, Z), (0.05, [2.0, 0.8, 0.25, 1]), (0.4, [1.2, 0.3, 0.05, 0.9]), (1, [0.2, 0.02, 0, 0])], shift=(0, 0.2, 1.2)),
          spin(), ground('soft-dot-wide', soft=0.3)),
        L('scar', 'Torn ground', ('spawner', {'mode': 'event', 'layer': 'crack', 'event': 'spot'}), life(2.2, 2.6),
          at(0.06), size([(0, 0.5), (0.05, 1.0), (1, 1.0)], 2.6, 3.4),
          colour([(0, [1, 1, 1, 0]), (0.05, [1, 1, 1, 0.9]), (0.8, [1, 1, 1, 0.8]), (1, [1, 1, 1, 0])]), spin(),
          ground('ground-scorch', soft=0.0, blend='alpha')),
        L('burst', 'Earth bursts', ('spawner', {'mode': 'event', 'layer': 'crack', 'event': 'spot'}), life(0.45, 0.6),
          at(1.4), size([(0, 0.4), (0.25, 1.0), (1, 1.1)], 3.0, 4.2), colour(DUST, 1.3, 1.8), spin(-25, 25),
          board(EARTH, blend='alpha')),
        L('rocks', 'Thrown rock', ('spawner', {'mode': 'event', 'layer': 'crack', 'event': 'spot'}), life(0.8, 1.3),
          at(0.5, 'sphere', radius=0.6), launch('cone', 5, 11, angle=35), physics(-30, 0.2),
          ('bounce', {'restitution': 0.25, 'friction': 0.7}), size([(0, 1.0), (1, 0.8)], 0.4, 0.8),
          colour([(0, [0.3, 0.25, 0.2, 1]), (0.85, [0.26, 0.22, 0.18, 1]), (1, [0.2, 0.17, 0.14, 0])]),
          spin(0, 360, -700, 700), CHUNKS, board(CHUNK, blend='alpha')),
        L('embers', 'Embers', ('spawner', {'mode': 'event', 'layer': 'crack', 'event': 'spot'}), life(0.5, 0.9),
          at(0.4, 'sphere', radius=0.4), launch('cone', 4, 9, angle=30), physics(-10, 1.0),
          size([(0, 0.3), (0.1, 1.0), (1, 0.0)], 0.2, 0.35, stretch=0.04), colour(EMBER, 1.0, 4.0, (0, 0.2, 2.0)),
          board('pin-dot', facing='velocity')),
        L('pillars', 'Dust pillars', ('spawner', {'mode': 'event', 'layer': 'crack', 'event': 'spot'}), life(1.0, 1.5),
          at(1.0, 'sphere', radius=0.6), launch('up', 2, 5), physics(1.0, 1.5), size([(0, 2.0), (1, 4.5)]),
          spin(0, 360, -30, 30), SMOKE_FLIP, colour(DUST, 0.8, 1.0), board('fire-smoke', blend='alpha', soft=1.0)),
    ], [light('light', '#ff7a30', 14.0, 1.0, 14.0, dur=20), sound('asset.audio.combat.building-collapse-2', 0.7, 1.2)])
    e['rift-hit'] = effect(h, 'rift-hit', 'Rift hit', 'Rock slams into a foe.', 24, [
        flash('flash', HOT_FAST, 2.6, y=1.2, secs=0.2, boost=2.5),
        debris('chips', 6, 3, 6, y=0.6, radius=0.4, w=0.4),
    ])
    e['rift-stone'] = effect(h, 'rift-stone', 'Rift stone', 'Heat glows at the foot of a rift stone.', 80, [
        L('glow', 'Fissure glow', ends(stream(3), 0.6), life(1.0, 1.4), at(0.15), size([(0, 0.8), (0.3, 1.0), (1, 0.9)], 3.0, 3.6),
          colour([(0, Z), (0.3, [0.9, 0.3, 0.05, 0.6]), (1, Z)], 0.5, 0.8), spin(), ground('soft-dot-wide')),
        L('embers', 'Embers', ends(stream(5)), life(0.8, 1.4), at(0.3, 'disc', radius=1.0), launch('up', 0.8, 2.0),
          ('turbulence', {'strength': 2.0, 'scale': 1.0, 'speed': 1.0}), size([(0, 0.0), (0.1, 1.0), (1, 0.0)], 0.3, 0.5),
          colour(EMBER, 1.0, 3.0, (0, 0.2, 1.6)), board('pin-dot')),
    ], loop=True)
    e['totem-cast'] = effect(h, 'totem-cast', 'Totem Blow cast', 'Golden power gathers into the totem.', 40, [
        flash('flash', GOLD_HOT, 4.5, y=3.0, secs=0.3, boost=2.0),
        L('drawn', 'Gathering light', burst(30), life(0.35, 0.45), at(2.8, 'sphere', radius=3.5, inner=0.6),
          launch('outward', -11, -8), size([(0, 0.5), (0.6, 1.0), (1, 0.6)], 0.5, 1.0, stretch=0.03),
          colour([(0, Z), (0.7, [1.6, 1.2, 0.5, 1]), (1, [2.0, 1.5, 0.7, 0])], 1.5, 3.0, (0, 0.2, 2.0)), spin(), board('star-glint')),
        ring('ring', GOLD_HOT, 3.0, 0.6, secs=0.4, texture='ring-thick'),
    ], [sound('asset.audio.spells.radiant-chime', 0.45, 0.8)])
    e['totem'] = effect(h, 'totem', 'Totem Blow', 'The totem glows with stored power.', 40, [
        L('aura', 'Power aura', ends(stream(10)), life(0.4, 0.6), at(3.0, 'sphere', radius=0.6), launch('up', 0.5, 1.5),
          size([(0, 0.6), (0.3, 1.0), (1, 0.5)], 2.6, 3.6), colour(GOLD, 0.9, 1.3, (0, 0.15, 1.3)), board('soft-dot-wide')),
        L('glints', 'Glints', ends(stream(14)), life(0.5, 0.9), shape('sphere', radius=1.2, offset=[0, 2.6, 0]),
          ('orbit', {'speed': [150, 260]}), launch('up', 0.3, 1.2), size(TWINKLE, 0.6, 1.0), colour(GOLD, 2.0, 4.0, (0, 0.2, 2.0)),
          spin(), board('star-glint')),
        L('ring', 'Power ring', ends(stream(3)), life(0.7), at(0.3), size([(0, 0.9), (1, 1.05)], 3.2, 3.2),
          colour(hold([1.4, 0.95, 0.3, 0.9], 0.3, 0.7), shift=(0, 0.2, 1.2)), spin(0, 360, 60, 60), ground('ring-thick')),
    ], loop=True)
    e['totem-hit'] = effect(h, 'totem-hit', 'Totem Blow hit', 'The empowered blow lands with a golden crack.', 50, [
        shadow('under', 6.0, secs=1.2),
        flash('flash', GOLD_HOT, 6.0, y=1.4, secs=0.25, boost=3.0),
        ring('shock', GOLD_HOT, 0.5, 4.0, secs=0.4, texture='ring-thick', boost=3.0),
        L('crack', 'Crack', burst(1), life(1.2), at(0.08), size([(0, 0.4), (0.06, 1.0), (1, 1.0)], 4.0, 4.0),
          colour([(0, [1, 1, 1, 0]), (0.05, [1, 1, 1, 0.9]), (1, [1, 1, 1, 0])]), spin(), ground('ground-scorch', soft=0.0, blend='alpha')),
        sparks('sparks', GOLD_HOT, 26, 8, 15, y=1.0, w=0.5),
        debris('rocks', 8, 4, 8, y=0.4, radius=0.6, w=0.5),
        dust('dust', 8, 1.0, 5, 9, w=(2.0, 4.0)),
    ], [light('light', '#ffc35a', 8.0, 1.5, 14.0, dur=8), sound('asset.audio.combat.blunt-3', 0.8, 0.8)])
    e['tremor'] = effect(h, 'tremor', 'Tremor', 'The ground jolts in a ring around him.', 40, [
        ring('shock', HOT_FAST, 0.5, 4.3, secs=0.4, texture='ring-thick', boost=2.0, follow=False),
        L('ripple', 'Ground ripple', stream(18, 0.3), life(0.35), at(0.3), size([(0, 0.15), (1, 1.0)], 9.0, 9.0),
          colour([(0, Z), (0.2, [0.5, 0.42, 0.34, 0.8]), (1, Z)], 0.5, 0.7), spin(), ground('ring-wispy'), follow=False),
        dust('dust', 12, 3.6, 2, 4, secs=(0.6, 1.0), w=(1.8, 3.2), follow=False),
        debris('pebbles', 10, 3, 6, y=0.3, radius=3.5, w=0.35, follow=False),
    ], [sound('asset.audio.combat.blunt-2', 0.6, 0.7)])
    e['tremor-hit'] = effect(h, 'tremor-hit', 'Tremor hit', 'A foe is jolted off its feet.', 20, [
        flash('flash', HOT_FAST, 2.0, y=0.8, secs=0.15, boost=2.0),
        dust('dust', 5, 0.5, 2, 4, secs=(0.5, 0.8), w=(1.4, 2.4)),
    ])
    e['quake-echo'] = effect(h, 'quake-echo', 'Quake Echo', 'A mighty slam; shockwaves echo out across the ground.', 120, [
        shadow('under', 22.0, secs=2.6),
        flash('flash', [(0, Z), (0.05, [2.6, 2.4, 3.2, 1]), (0.3, [1.2, 0.9, 2.2, 0.9]), (1, [0.2, 0.1, 0.6, 0])], 14.0, y=2.0,
              secs=0.35, boost=3.0),
        ring('shock', STORM, 0.5, 9.0, secs=0.45, texture='ring-thick', boost=3.0),
        ring('echo1', STORM, 0.5, 9.0, secs=0.5, texture='ring-clean', boost=2.5, t=0.25),
        ring('echo2', STORM, 0.5, 9.0, secs=0.55, texture='ring-clean', boost=2.0, t=0.5),
        ring('echo3', STORM, 0.5, 9.0, secs=0.6, texture='ring-wispy', boost=1.5, t=0.75),
        L('smear', 'Smear rings', stream(26, 0.4), life(0.35), at(0.4), size([(0, 0.1), (1, 1.0)], 18.0, 18.0),
          colour(STORM_SOFT, 0.5, 0.9, (0, 0.1, 1.0)), spin(), ground('ring-wispy')),
        L('scorch', 'Cracked ground', burst(1), life(2.8), at(0.06), size([(0, 0.4), (0.04, 1.0), (1, 1.0)], 11.0, 11.0),
          colour([(0, [1, 1, 1, 0]), (0.04, [1, 1, 1, 0.95]), (0.75, [1, 1, 1, 0.8]), (1, [1, 1, 1, 0])]), spin(),
          ground('ground-scorch', soft=0.0, blend='alpha')),
        L('veins', 'Glowing veins', burst(1), life(1.8), at(0.12), size([(0, 0.4), (0.05, 1.0), (1, 1.0)], 10.0, 10.0),
          colour([(0, Z), (0.05, [1.4, 1.0, 2.4, 1]), (0.4, [0.6, 0.3, 1.5, 0.8]), (1, Z)], shift=(0, 0.2, 1.0)), spin(),
          ground('bloom-sigil')),
        L('sparks', 'Sparks', burst(60), life(0.5, 0.9), shape('ring', radius=1.5, height=0.3, offset=[0, 0.6, 0]),
          launch('outward', 16, 28), physics(6, 2.8), size([(0, 0.3), (0.07, 1.0), (1, 0.0)], 0.5, 0.8, stretch=0.07),
          colour(STORM, 1.0, 5.0, (0, 0.25, 3.5)), board('pin-dot', facing='velocity')),
        debris('rocks', 26, 7, 15, y=0.6, radius=2.5, secs=(1.0, 1.8), w=0.8),
        dust('dust', 20, 3.0, 12, 20, secs=(0.9, 1.5), w=(3.5, 7.0)),
        L('column', 'Column', stream(60, 0.3), life(0.3, 0.5), shape('cylinder', radius=1.2, height=0.3, offset=[0, 0.3, 0]),
          launch('up', 30, 45), physics(15, 0), size([(0, 1.0), (1, 0.5)], 0.8, 1.6, stretch=0.1),
          colour(STORM, 0.6, 1.6, (0, 0.0, 2.0)), board('soft-beam-thin', facing='velocity')),
        glints('motes', STORM, 70, 7.0, y=1.0, secs=(0.8, 1.6), up=4.0, w=0.9, spread=0.5, t=0.2),
    ], [light('light', '#9d7bff', 22.0, 2.0, 30.0, dur=14), light('glow', '#ff8a40', 12.0, 0.5, 10.0, dur=24),
        sound('asset.audio.combat.building-collapse-1', 1.0, 0.8)])
    e['echo-hit'] = effect(h, 'echo-hit', 'Quake Echo hit', 'An echo bursts under a foe.', 40, [
        flash('flash', STORM, 3.0, y=1.2, secs=0.2, boost=2.5),
        ring('ring', STORM, 0.3, 2.6, secs=0.4, texture='ring-thick', boost=2.5, t=0.15),
        L('spike', 'Echo spike', burst(8, 0.15), life(0.25, 0.35), at(0.3, 'disc', radius=0.6), launch('up', 12, 18),
          size([(0, 0.5), (0.2, 1.0), (1, 0.0)], 0.5, 0.8, stretch=0.05), colour(STORM, 1.0, 2.5, (0, 0.1, 2.5)),
          board('soft-beam-thin', facing='velocity')),
    ], [sound('asset.audio.combat.blunt-4', 0.35, 1.2)])
    return e


# ---------------------------------------------------------------------------------------
# Titan Horn

def titan_horn_effects():
    h = 'titan-horn'
    e = {}
    e['mace-flight'] = effect(h, 'mace-flight', 'Hurled Mace in flight', 'A crackling mace tumbles through the air.', 80, [
        L('glow', 'Glow', stream(20), life(0.12, 0.2), at(0.0, follow='emitter'), size([(0, 1.0), (1, 1.0)], 4.2, 5.0),
          colour(STEEL, 0.6, 0.8, (0, 0.2, 1.4)), board('soft-dot-wide')),
        L('head', 'Mace', stream(30), life(0.08, 0.12), at(0.0, follow='emitter'), size([(0, 1.0), (1, 1.2)], 2.6, 3.2),
          colour([(0, [1.9, 2.0, 2.4, 1]), (1, [1.0, 1.1, 1.8, 0])], shift=(0, 0.1, 2.0)), spin(0, 360, 720, 720), board('burst-flash')),
        L('star', 'Spikes', stream(20), life(0.08, 0.12), at(0.0, follow='emitter'), size([(0, 1.0), (1, 1.1)], 2.4, 3.0),
          colour(STEEL, 1.2, 1.6, (0, 0.1, 2.0)), spin(0, 360, 900, 900), board('cross-glint')),
        L('trail', 'Trail', stream(90), life(0.3, 0.42), at(0.0), size([(0, 1.0), (0.6, 0.7), (1, 0.0)], 1.5, 1.5),
          colour(STEEL, 1.2, 1.2, (0, 0.2, 1.4)), ('ribbon', {'texture': WAKE, 'blend': 'additive', 'tiling': 1.0})),
        L('arcs', 'Arcs', stream(40), life(0.06, 0.1), at(0.0, 'sphere', radius=0.6), size([(0, 1.0), (1, 0.8)], 1.6, 2.6),
          colour(STORM, 1.0, 2.0, (0, 0.1, 2.5)), spin(), board(LIGHTNING)),
        L('sparks', 'Sparks', stream(50), life(0.2, 0.45), at(0.0, 'sphere', radius=0.3), launch('random', 2, 6), physics(-6, 1.5),
          size([(0, 1.0), (1, 0.0)], 0.25, 0.4, stretch=0.04), colour(STEEL, 1, 3, (0, 0.2, 2.5)), board('pin-dot', facing='velocity')),
    ], [sound('asset.audio.combat.spark-2', 0.4, 0.9)])
    e['mace-impact'] = effect(h, 'mace-impact', 'Hurled Mace impact', 'A storm of steel-white force where the mace lands.', 70, [
        shadow('under', 10.0, secs=1.4),
        flash('flash', STEEL, 11.0, y=1.6, secs=0.32, boost=3.0),
        flash('core', WHITE_FAST, 5.0, y=1.4, secs=0.2, texture='soft-dot-wide', boost=3.0),
        ring('shock', STEEL, 0.5, 5.0, secs=0.45, texture='ring-thick', boost=3.0),
        ring('wave', STORM_SOFT, 0.5, 6.0, secs=0.6, texture='ring-wispy', boost=2.0),
        L('crater', 'Crater glow', burst(1), life(1.1), at(0.25), size([(0, 0.4), (0.08, 1.0), (1, 1.05)], 6.4, 6.4),
          colour([(0, Z), (0.05, [1.5, 1.6, 2.0, 1]), (0.4, [0.7, 0.8, 1.3, 0.8]), (1, Z)], shift=(0, 0.2, 1.4)),
          spin(), ground('bloom-sigil')),
        rays('rays', STEEL, 90, 0.3, 1.2, 30.0, length=0.12, w=(0.8, 1.6)),
        L('arcs', 'Arcs', stream(50, 0.6), life(0.08, 0.14), shape('disc', radius=3.4, offset=[0, 0.8, 0]),
          size([(0, 1.0), (1, 0.8)], 2.0, 3.2), colour(STORM, 1.0, 2.5, (0, 0.1, 2.5)), spin(), board(LIGHTNING)),
        sparks('sparks', STEEL, 50, 10, 19, y=1.2, w=0.55),
        debris('chips', 10, 4, 9, y=0.4, radius=0.6, w=0.5),
        dust('dust', 12, 1.4, 6, 11, w=(2.4, 4.6)),
    ], [light('light', '#c8d6ff', 13.0, 1.5, 26.0, dur=14), sound('asset.audio.combat.spark-4', 0.8, 0.8)])
    e['cleave'] = effect(h, 'cleave', 'Sweep', 'A pale arc of the greatsword passes through.', 20, [
        L('arc', 'Arc', burst(1), life(0.25), at(1.6), size([(0, 0.5), (0.2, 1.0), (1, 1.1)], 3.4, 3.4),
          colour(STEEL, 0.9, 1.2, (0, 0.1, 1.8)), spin(-30, 30), board(SLASH, blend='alpha')),
        sparks('sparks', STEEL, 6, 3, 6, y=1.4, secs=(0.2, 0.35), w=0.25),
    ])
    e['rally-cry'] = effect(h, 'rally-cry', 'Rally Cry', 'A golden war cry rolls out over his allies.', 70, [
        flash('flash', GOLD_HOT, 6.0, y=3.5, secs=0.3, boost=2.5),
        L('voice', 'Sound rings', stream(8, 0.5), life(0.5, 0.6), at(3.4), size([(0, 0.2), (1, 1.0)], 7.0, 8.0),
          colour(GOLD_HOT, 0.5, 0.8, (0, 0.2, 1.5)), board('ring-clean', soft=0.5)),
        ring('shock', GOLD_HOT, 0.5, 13.0, secs=0.6, texture='ring-clean', boost=2.0),
        ring('wave', GOLD, 0.5, 13.0, secs=0.9, texture='ring-wispy', boost=0.8, t=0.15),
        pool('pool', GOLD, 20.0, secs=1.0, lo=0.12, hi=0.18),
        rays('rays', GOLD_HOT, 70, 0.5, 2.0, 20.0),
        glints('glints', GOLD, 80, 9.0, y=1.0, secs=(0.8, 1.4), up=5.0, w=0.8, spread=0.6),
    ], [light('light', '#ffc35a', 16.0, 3.0, 16.0, dur=16), sound('asset.audio.voices.east-elite', 0.0, 1.0)])
    e['rallied'] = effect(h, 'rallied', 'Rallied', 'Gold glints on a rallied ally.', 40, [
        L('ring', 'Rally ring', ends(stream(3)), life(0.7), at(0.3), size([(0, 0.6), (0.08, 1.0), (1, 1.0)], 3.0, 3.0),
          colour(hold([1.4, 0.95, 0.3, 0.9], 0.3, 0.7), shift=(0, 0.2, 1.2)), spin(0, 360, 60, 60), ground('ring-thick')),
        L('glints', 'Glints', ends(stream(8)), life(0.6, 1.0), shape('cylinder', radius=0.8, height=2.0, offset=[0, 0.5, 0]),
          launch('up', 1.0, 2.5), size(TWINKLE, 0.6, 0.9), colour(GOLD, 2.0, 3.5, (0, 0.2, 1.8)), spin(), board('star-glint')),
    ], loop=True)
    e['might-cast'] = effect(h, 'might-cast', 'Titan Might', 'He roars and erupts in a column of furious fire.', 90, [
        shadow('under', 12.0, secs=2.0),
        flash('flash', FURY, 12.0, y=3.0, secs=0.35, boost=3.0),
        ring('shock', FURY, 0.5, 7.5, secs=0.45, texture='ring-thick', boost=3.0),
        L('scorch', 'Scorch', burst(1), life(2.2), at(0.06), size([(0, 0.4), (0.05, 1.0), (1, 1.0)], 7.0, 7.0),
          colour([(0, [1, 1, 1, 0]), (0.05, [1, 1, 1, 0.9]), (1, [1, 1, 1, 0])]), spin(), ground('ground-scorch', soft=0.0, blend='alpha')),
        L('flames', 'Fire column', stream(30, 0.9), life(0.6, 0.95), shape('cylinder', radius=1.2, height=0.5, offset=[0, 1.5, 0]),
          launch('cone', 6, 12, angle=12), physics(6, 1.5), size([(0, 0.6), (0.3, 1.0), (1, 0.8)], 8.0, 12.0),
          colour(FIRE_IN, 0.9, 1.2, (0, 0.1, 0.8)), spin(-10, 10), FIRE_LOOP, board('fire-loop', soft=1.0)),
        L('core', 'White core', stream(40, 0.5), life(0.3, 0.45), shape('cylinder', radius=0.5, height=0.3),
          launch('up', 30, 45), physics(15, 0), size([(0, 1.0), (1, 0.5)], 0.8, 1.3, stretch=0.1),
          colour(GOLD_HOT, 1.0, 2.0, (0, 0.0, 2.0)), board('soft-beam-thin', facing='velocity')),
        sparks('sparks', FURY, 40, 10, 20, y=1.6, w=0.5, gravity=-8),
        L('embers', 'Embers', stream(40, 1.2), life(0.9, 1.6), shape('cylinder', radius=2.5, inner=0.2, height=2.0),
          launch('cone', 4, 10, angle=25), physics(2, 0.7), ('orbit', {'speed': [-90, 90]}),
          size([(0, 0.2), (0.15, 0.7), (0.5, 0.4), (0.7, 0.7), (1, 0.0)], 0.4, 0.9), colour(EMBER, 1.0, 5.0, (0, 0.2, 2.0)),
          spin(0, 360, -300, 300), board('pin-dot')),
        dust('smoke', 10, 1.5, 4, 7, secs=(1.2, 1.8), w=(3.0, 6.0),
             grad=[(0, [0.3, 0.12, 0.05, 0]), (0.2, [0.12, 0.08, 0.07, 0.5]), (1, [0.08, 0.08, 0.08, 0])]),
    ], [light('light', '#ff5a2a', 16.0, 3.0, 26.0, dur=24), sound('asset.audio.combat.shell-2', 0.9, 0.7)])
    e['might'] = effect(h, 'might', 'Titan Might', 'Red fury burns around him.', 40, [
        L('flames', 'Fury flames', ends(stream(9), 0.5), life(0.6, 0.9), shape('cylinder', radius=0.9, inner=0.6, height=0.6, offset=[0, 1.0, 0]),
          launch('up', 1.0, 2.5), physics(3, 1.0), size([(0, 0.6), (0.3, 1.0), (1, 0.8)], 4.0, 5.5),
          colour([(0, [1, 0.6, 0.5, 0]), (0.25, [1.2, 0.55, 0.45, 0.85]), (0.75, [1.1, 0.4, 0.3, 0.7]), (1, [1, 0.3, 0.2, 0])], 0.8, 1.1, (0, 0.2, 0.6)),
          spin(-15, 15), FIRE_LOOP, board('fire-loop', soft=0.6)),
        L('embers', 'Embers', ends(stream(16)), life(0.6, 1.1), shape('cylinder', radius=1.0, height=2.0, offset=[0, 0.3, 0]),
          launch('up', 1.5, 4.0), ('orbit', {'speed': [60, 140]}), size([(0, 0.0), (0.1, 1.0), (1, 0.0)], 0.35, 0.6),
          colour(EMBER, 1.0, 4.0, (0, 0.2, 2.0)), board('pin-dot')),
        L('glow', 'Glow', ends(stream(3)), life(0.8, 1.0), at(0.3), size([(0, 0.8), (0.3, 1.0), (1, 0.9)], 4.0, 4.5),
          colour([(0, Z), (0.3, [0.9, 0.2, 0.05, 0.5]), (1, Z)], 0.6, 0.8), ground('soft-disc')),
    ], [light('light', '#ff4a20', 6.0, 2.0, 4.0, flicker=True)], loop=True)
    return e


# ---------------------------------------------------------------------------------------
# Stormfly

def stormfly_effects():
    h = 'stormfly'
    e = {}
    e['spark-cast'] = effect(h, 'spark-cast', 'Forked Spark cast', 'Lightning crackles from his hand.', 20, [
        flash('flash', STORM, 3.0, y=2.6, secs=0.18, boost=2.5),
        L('arcs', 'Arcs', burst(4), life(0.08, 0.14), at(2.6, 'sphere', radius=0.5), size([(0, 1.0), (1, 0.8)], 1.2, 1.8),
          colour(STORM, 1.0, 2.0, (0, 0.1, 2.5)), spin(), board(LIGHTNING)),
    ], [sound('asset.audio.combat.spark-1', 0.5, 1.2)])
    e['spark-hop'] = effect(h, 'spark-hop', 'Forked Spark hop', 'A forked bolt leaps to the next foe.', 20, [
        flash('flash', STORM, 2.8, y=1.4, secs=0.18, texture='star-glint', boost=2.5),
        sparks('sparks', STORM, 14, 4, 8, y=1.4, secs=(0.15, 0.35), w=0.3, gravity=-4),
        L('arcs', 'Arcs', stream(30, 0.25), life(0.06, 0.1), at(1.4, 'sphere', radius=0.6), size([(0, 1.0), (1, 0.8)], 1.2, 1.8),
          colour(STORM, 1.0, 2.0, (0, 0.1, 2.5)), spin(), board(LIGHTNING)),
    ], [hop_beam('bolt', '#b49cff', '#8a5cff', 0.7, 2), hop_beam('core', '#ffffff', '#e6deff', 0.18, 0, blend='additive', intensity=2.0),
        light('light', '#a58cff', 5.0, 1.2, 8.0, dur=6), sound('asset.audio.combat.spark-3', 0.5, 1.1)])
    e['skybolt-cast'] = effect(h, 'skybolt-cast', 'Skybolt cast', 'His staff flares as he calls the bolt.', 20, [
        flash('flash', STORM, 3.6, y=3.8, secs=0.2, boost=2.5),
        sparks('sparks', STORM, 12, 4, 8, y=3.8, secs=(0.15, 0.3), w=0.3, gravity=0),
    ])
    e['skybolt'] = effect(h, 'skybolt', 'Skybolt', 'A bolt from the sky strikes the foe.', 50, [
        flash('flash', STORM, 7.0, y=1.5, secs=0.25, boost=3.0),
        lightning_strike('bolt', STORM, 34.0, 2.6, secs=0.3),
        lightning_strike('bolt2', STORM, 34.0, 1.6, secs=0.2, rate=20, t=0.05),
        ring('ring', STORM, 0.5, 3.4, secs=0.4, texture='ring-thick', boost=3.0),
        L('scorch', 'Scorch', burst(1), life(1.6), at(0.06), size([(0, 0.4), (0.05, 1.0), (1, 1.0)], 3.4, 3.4),
          colour([(0, [1, 1, 1, 0]), (0.05, [1, 1, 1, 0.85]), (1, [1, 1, 1, 0])]), spin(), ground('ground-scorch', soft=0.0, blend='alpha')),
        sparks('sparks', STORM, 26, 8, 15, y=0.8, w=0.45),
        L('crackle', 'Crackle', stream(20, 0.6, 0.15), life(0.06, 0.1), at(0.8, 'sphere', radius=0.9),
          size([(0, 1.0), (1, 0.8)], 0.8, 1.4), colour(STORM, 1.0, 2.0, (0, 0.1, 2.0)), spin(), board(LIGHTNING)),
    ], [light('light', '#b8a8ff', 14.0, 3.0, 26.0, dur=8), sound('asset.audio.combat.spark-4', 0.9, 0.7)])
    e['charge'] = effect(h, 'charge', 'Charged Air', 'The air around him crackles after a spell.', 30, [
        L('arcs', 'Arcs', stream(36, 0.35), life(0.06, 0.12), shape('ring', radius=3.0, height=1.6, offset=[0, 0.4, 0]),
          size([(0, 1.0), (1, 0.8)], 1.4, 2.2), colour(STORM, 1.0, 2.0, (0, 0.1, 2.0)), spin(), board(LIGHTNING)),
        ring('ring', STORM_SOFT, 0.6, 6.0, secs=0.5, texture='ring-wispy', boost=1.2),
    ], [sound('asset.audio.combat.spark-2', 0.35, 1.3)])
    e['charge-hit'] = effect(h, 'charge-hit', 'Charged Air shock', 'A crackle of static on a nearby foe.', 20, [
        L('arcs', 'Arcs', stream(30, 0.25), life(0.06, 0.1), at(1.4, 'sphere', radius=0.6), size([(0, 1.0), (1, 0.8)], 1.0, 1.6),
          colour(STORM, 0.8, 1.8, (0, 0.1, 2.0)), spin(), board(LIGHTNING)),
        flash('flash', STORM, 1.8, y=1.4, secs=0.15, texture='star-glint', boost=2.0),
    ])
    e['thunderfall-call'] = effect(h, 'thunderfall-call', 'Thunderfall call', 'The sage raises his staff and the storm answers.', 80, [
        shadow('under', 14.0, secs=1.8),
        flash('flash', STORM, 14.0, y=4.0, secs=0.4, boost=3.0),
        L('crown', 'Lightning crown', stream(40, 0.6), life(0.06, 0.1), at(4.2, 'sphere', radius=1.0),
          launch('up', 280, 380), size([(0, 1.0), (1, 0.7)], 2.4, 3.6, stretch=0.05), colour(STORM, 1.0, 2.5, (0, 0.15, 3.0)),
          board(LIGHTNING, facing='velocity')),
        lightning_strike('bolt', STORM, 40.0, 5.0, secs=0.5, rate=30),
        ring('shock', STORM, 0.5, 8.0, secs=0.5, texture='ring-thick', boost=3.0),
        ring('wave', STORM_SOFT, 0.5, 12.0, secs=0.8, texture='ring-wispy', boost=1.5, t=0.1),
        L('arcs', 'Ground arcs', stream(50, 0.8), life(0.06, 0.12), shape('disc', radius=5.0, offset=[0, 0.5, 0]),
          size([(0, 1.0), (1, 0.8)], 1.8, 3.0), colour(STORM, 1.0, 2.0, (0, 0.1, 2.0)), spin(), board(LIGHTNING)),
        glints('motes', STORM, 80, 5.0, y=2.0, secs=(0.8, 1.4), up=6.0, w=0.8, spread=0.8),
    ], [light('light', '#a890ff', 20.0, 5.0, 32.0, dur=20), sound('asset.audio.combat.spark-1', 1.0, 0.6)])
    e['thunderfall'] = effect(h, 'thunderfall', 'Thunderfall', 'A great bolt of the storm strikes the hero.', 90, [
        shadow('under', 10.0, secs=2.0),
        flash('flash', STORM, 12.0, y=2.0, secs=0.35, boost=3.5),
        lightning_strike('bolt', STORM, 46.0, 6.5, secs=0.45, rate=30),
        lightning_strike('bolt2', STORM, 46.0, 3.5, secs=0.35, rate=24, t=0.08),
        L('column', 'Column', stream(60, 0.35), life(0.25, 0.4), shape('cylinder', radius=0.8, height=0.3),
          launch('up', 40, 60), size([(0, 1.0), (1, 0.6)], 1.2, 2.0, stretch=0.12), colour(STORM, 0.6, 1.4, (0, 0.0, 2.0)),
          board('soft-beam', facing='velocity')),
        ring('shock', STORM, 0.5, 6.0, secs=0.45, texture='ring-thick', boost=3.0),
        ring('wave', STORM_SOFT, 0.5, 8.0, secs=0.7, texture='ring-wispy', boost=1.5, t=0.1),
        L('scorch', 'Scorch', burst(1), life(2.2), at(0.06), size([(0, 0.4), (0.04, 1.0), (1, 1.0)], 5.5, 5.5),
          colour([(0, [1, 1, 1, 0]), (0.04, [1, 1, 1, 0.95]), (1, [1, 1, 1, 0])]), spin(), ground('ground-scorch', soft=0.0, blend='alpha')),
        sparks('sparks', STORM, 50, 12, 22, y=0.8, w=0.6, bright=(1, 5)),
        L('crackle', 'Lingering crackle', stream(24, 1.2, 0.2), life(0.06, 0.1), at(1.0, 'sphere', radius=1.4),
          size([(0, 1.0), (1, 0.8)], 1.0, 1.8), colour(STORM, 0.8, 1.8, (0, 0.1, 2.0)), spin(), board(LIGHTNING)),
        dust('smoke', 8, 1.0, 3, 6, secs=(1.0, 1.6), w=(2.5, 5.0), grad=SMOKE_V),
    ], [light('light', '#c0b0ff', 18.0, 4.0, 36.0, dur=10), sound('asset.audio.combat.spark-4', 1.0, 0.55)])
    return e


# ---------------------------------------------------------------------------------------
# Undertow

def undertow_effects():
    h = 'undertow'
    e = {}
    e['splash-flight'] = effect(h, 'splash-flight', 'Splash in flight', 'A gush of pond water flies at the foe.', 60, [
        L('body', 'Water body', stream(40), life(0.1, 0.16), at(0.0, 'sphere', radius=0.3, follow='emitter'),
          size([(0, 1.0), (1, 1.3)], 1.4, 2.0), colour(DEEP), spin(), board(SPLASH, blend='alpha')),
        L('shine', 'Shine', stream(20), life(0.1, 0.15), at(0.0, follow='emitter'), size([(0, 1.0), (1, 1.0)], 1.8, 2.2),
          colour(WATER, 0.5, 0.8, (0, 0.2, 1.0)), board('soft-dot-wide')),
        L('drops', 'Droplets', stream(60), life(0.35, 0.6), at(0.0, 'sphere', radius=0.4), launch('random', 0.5, 2.5),
          physics(-14, 0.3), size([(0, 0.25), (1, 0.15)], 0.8, 1.2, stretch=0.03), colour(FOAM), board(MOTE, blend='alpha')),
        L('trail', 'Spray', stream(90), life(0.3, 0.42), at(0.0), size([(0, 1.0), (0.6, 0.7), (1, 0.0)], 1.2, 1.2),
          colour(WATER, 0.9, 0.9, (0, 0.2, 1.2)), ('ribbon', {'texture': WAKE, 'blend': 'additive', 'tiling': 1.0})),
    ], [sound('asset.audio.combat.acid-1', 0.5, 0.8)])
    e['splash-impact'] = effect(h, 'splash-impact', 'Splash impact', 'Water bursts over the foe.', 40, [
        flash('flash', WATER, 3.4, y=1.6, secs=0.2, boost=2.0),
        L('splash', 'Splash', burst(2), life(0.45, 0.6), at(1.6), size([(0, 0.3), (0.2, 1.0), (1, 1.15)], 3.6, 4.4),
          colour(FOAM), spin(-30, 30), board(SPLASH, blend='alpha')),
        ring('ripple', WATER, 0.5, 2.8, secs=0.6, texture='ring-wispy', boost=1.0),
        L('drops', 'Droplets', burst(22), life(0.5, 0.8), at(1.4, 'sphere', radius=0.4), launch('cone', 4, 8, angle=60),
          physics(-20, 0.5), ('bounce', {'onHit': 'die'}), size([(0, 0.35), (1, 0.25)], 0.8, 1.2, stretch=0.03), colour(FOAM),
          board(MOTE, blend='alpha')),
    ], [sound('asset.audio.combat.acid-3', 0.6, 0.8)])
    e['soaked'] = effect(h, 'soaked', 'Soaked', 'Water drips from a soaked, slowed foe.', 40, [
        L('drips', 'Drips', ends(stream(12)), life(0.4, 0.7), shape('cylinder', radius=0.8, height=1.2, offset=[0, 1.5, 0]),
          physics(-12, 0.2), size([(0, 0.3), (1, 0.2)], 1.6, 2.2, stretch=0.03), colour(FOAM), board(MOTE, blend='alpha')),
        L('puddle', 'Puddle', ends(stream(3)), life(0.7), at(0.1), size([(0, 0.5), (0.1, 1.0), (1, 1.0)], 2.6, 2.6),
          colour(hold([0.15, 0.35, 0.7, 0.55], 0.3, 0.7)), ground('ground-scorch', soft=0.0, blend='alpha')),
        L('shine', 'Shine', ends(stream(4)), life(0.6, 1.0), at(0.15, 'disc', radius=0.9), size(TWINKLE, 0.6, 0.9),
          colour(WATER, 1.5, 3.0, (0, 0.2, 1.5)), board('star-glint')),
    ], loop=True)
    e['shell-cleanse'] = effect(h, 'shell-cleanse', 'Hard Shell cleanse', 'His shell sheds every curse in a burst of water.', 40, [
        flash('flash', WATER, 5.0, y=2.0, secs=0.25, boost=2.0),
        L('shell', 'Shell', burst(1), life(0.5), at(2.0), size([(0, 0.6), (0.2, 1.0), (1, 1.2)], 4.5, 4.5),
          colour(WATER, 0.7, 0.9, (0, 0.2, 1.0)), board('ring-thick')),
        L('drops', 'Droplets', burst(30), life(0.5, 0.8), at(2.0, 'sphere', radius=1.0, fill='surface'), launch('outward', 4, 8),
          physics(-20, 0.5), size([(0, 0.35), (1, 0.25)], 0.8, 1.2, stretch=0.03), colour(FOAM), board(MOTE, blend='alpha')),
        glints('glints', WATER, 20, 1.2, y=2.5, secs=(0.4, 0.8), spread=0.3),
    ], [sound('asset.audio.combat.acid-4', 0.5, 0.7)])
    e['clamp-smash'] = effect(h, 'clamp-smash', 'Clamp Smash', 'A slam that throws up muddy water all around him.', 60, [
        shadow('under', 11.0, secs=1.2),
        flash('flash', STEEL, 8.0, y=1.0, secs=0.25, boost=2.5),
        ring('shock', STEEL, 0.5, 5.6, secs=0.4, texture='ring-thick', boost=2.5),
        ring('ripple', WATER, 0.5, 6.0, secs=0.7, texture='ring-wispy', boost=1.0, t=0.08),
        L('splash', 'Mud splash', burst(8), life(0.45, 0.65), shape('ring', radius=3.2, height=0.2, offset=[0, 1.0, 0]),
          size([(0, 0.3), (0.25, 1.0), (1, 1.1)], 2.6, 3.6), colour(MUD), spin(-30, 30), board(SPLASH, blend='alpha')),
        L('drops', 'Mud drops', burst(36), life(0.5, 0.9), shape('ring', radius=1.5, height=0.3, offset=[0, 0.5, 0]),
          launch('cone', 6, 11, angle=55), physics(-25, 0.4), ('bounce', {'onHit': 'die'}),
          size([(0, 0.4), (1, 0.3)], 0.6, 1.0, stretch=0.03), colour(MUD), board(MOTE, blend='alpha')),
        dust('dust', 12, 1.5, 7, 11, w=(2.2, 4.0)),
        sparks('sparks', STEEL, 20, 8, 14, y=0.8, w=0.4),
    ], [light('light', '#c8d6ff', 8.0, 1.5, 10.0, dur=8), sound('asset.audio.combat.blunt-4', 0.9, 0.75)])
    e['feeble'] = effect(h, 'feeble', 'Clamp Smash weakness', 'Dull water weighs on a weakened foe.', 40, [
        L('drips', 'Heavy drips', ends(stream(6)), life(0.5, 0.8), shape('cylinder', radius=0.6, height=0.6, offset=[0, 2.4, 0]),
          physics(-10, 0.2), size([(0, 0.35), (1, 0.25)], 1.6, 2.2, stretch=0.03), colour(MUD), board(MOTE, blend='alpha')),
        L('ring', 'Weak ring', ends(stream(3)), life(0.7), at(0.3), size([(0, 0.6), (0.08, 1.0), (1, 1.0)], 2.6, 2.6),
          colour(hold([0.15, 0.25, 0.45, 0.6], 0.3, 0.7)), spin(0, 360, -30, -30), ground('ring-wispy')),
    ], loop=True)
    e['pond-surge'] = effect(h, 'pond-surge', 'Pond Surge', 'The pond bursts from the ground in a racing ring of spouts.', 110, [
        shadow('under', 38.0, secs=2.4),
        flash('flash', WATER, 12.0, y=1.5, secs=0.35, boost=2.5),
        ring('shock', WATER, 0.5, 18.0, secs=0.75, texture='ring-clean', boost=2.0),
        ring('foam', [(0, Z), (0.1, [1.6, 1.8, 2.0, 1]), (0.6, [0.6, 0.8, 1.2, 0.6]), (1, Z)], 0.5, 18.5, secs=0.85,
             texture='ring-wispy', boost=1.0),
        L('front', 'Racing spouts', stream(110, 0.75), life(0.55, 0.8), shape('ring', radius=1.0, height=0.2, offset=[0, 1.4, 0]),
          launch('outward', 22, 24), physics(-6, 0.0), ('emit', {'when': 'interval', 'interval': 0.12, 'chance': 0.5}, 'spout'),
          size([(0, 0.4), (0.2, 1.0), (1, 0.8)], 2.4, 3.4), colour(FOAM), spin(-30, 30), board(SPLASH, blend='alpha')),
        L('spouts', 'Spouts', ('spawner', {'mode': 'event', 'layer': 'front', 'event': 'spout'}), life(0.5, 0.8),
          launch('up', 9, 15), physics(-24, 0.2), size([(0, 0.6), (0.3, 1.0), (1, 0.5)], 1.2, 2.0, stretch=0.06),
          colour(DEEP), board(MOTE, facing='velocity', blend='alpha')),
        L('spray', 'Spray', ('spawner', {'mode': 'event', 'layer': 'front', 'event': 'spout'}), life(0.6, 1.0),
          shape('sphere', radius=0.6), launch('cone', 5, 10, angle=40), physics(-22, 0.4),
          size([(0, 0.4), (1, 0.3)], 0.6, 1.0, stretch=0.03), colour(FOAM), board(MOTE, blend='alpha')),
        L('glow', 'Water glow', stream(80, 0.7), life(0.4, 0.6), shape('ring', radius=1.0, height=0.2, offset=[0, 0.6, 0]),
          launch('outward', 22, 24), size([(0, 0.6), (0.3, 1.0), (1, 0.8)], 3.0, 4.0), colour(WATER, 0.4, 0.8, (0, 0.2, 1.2)),
          board('soft-dot-wide')),
        glints('glints', WATER, 90, 14.0, y=1.0, secs=(0.8, 1.4), up=4.0, w=0.8, spread=0.8, t=0.2),
    ], [light('light', '#6aa8ff', 26.0, 2.0, 26.0, dur=24), sound('asset.audio.combat.acid-4', 1.0, 0.5),
        sound('asset.audio.combat.blunt-4', 0.8, 0.6) | {'id': 'slam'}])
    e['surge-hit'] = effect(h, 'surge-hit', 'Pond Surge hit', 'A spout of water bursts under a foe and tosses it.', 60, [
        L('spout', 'Spout', burst(18), life(0.6, 0.9), at(0.2, 'disc', radius=0.6), launch('cone', 10, 18, angle=12),
          physics(-24, 0.2), size([(0, 0.6), (0.3, 1.0), (1, 0.5)], 1.4, 2.4, stretch=0.06), colour(DEEP),
          board(MOTE, facing='velocity', blend='alpha')),
        L('splash', 'Splash', burst(1), life(0.5), at(1.2), size([(0, 0.3), (0.2, 1.0), (1, 1.1)], 3.6, 3.6),
          colour(FOAM), spin(-30, 30), board(SPLASH, blend='alpha')),
        L('drops', 'Spray', burst(20), life(0.7, 1.1), at(2.0, 'sphere', radius=0.6), launch('cone', 5, 10, angle=50),
          physics(-22, 0.4), size([(0, 0.4), (1, 0.3)], 0.6, 1.0, stretch=0.03), colour(FOAM), board(MOTE, blend='alpha')),
        flash('flash', WATER, 2.6, y=1.2, secs=0.2, boost=2.0),
    ])
    return e


# ---------------------------------------------------------------------------------------
# Abilities

CAST_FIXED = {'cancelBeforeRelease': 'refund',
              'revalidateAtRelease': ['caster', 'target', 'range', 'visibility', 'relationship']}


def rp(name):
    return {'rankParameter': name}


def ranks(**params):
    n = len(next(iter(params.values())))
    return [{k: v[i] for k, v in params.items()} for i in range(n)]


def cast(prepare, recover, mana, cooldown, channel=None):
    c = {'prepareTicks': prepare, 'recoverTicks': recover,
         'cost': {'resource': 'mana', 'amount': mana, 'commit': 'release'},
         'cooldown': {'ticks': cooldown, 'start': 'release', 'scope': 'ability'}, **CAST_FIXED}
    if channel:
        c['channel'] = channel
    return c


PASSIVE_CAST = cast(0, 0, 0, 0)
SELF = {'kind': 'self', 'relations': ['ally'], 'allowSelf': True, 'alive': True, 'visible': True, 'range': 0,
        'outOfRange': 'reject'}


def unit_aim(rng, relations=('enemy',)):
    return {'kind': 'unit', 'relations': list(relations), 'allowSelf': False, 'alive': True, 'visible': True,
            'range': rng, 'outOfRange': 'reject'}


def point_aim(rng, radius=None):
    t = {'kind': 'point', 'relations': ['enemy'], 'allowSelf': False, 'alive': True, 'visible': True, 'range': rng,
         'outOfRange': 'reject'}
    if radius:
        t['radius'] = radius
    return t


def query(radius, center='caster', relations=('enemy',), **more):
    return dict({'center': center, 'radius': radius, 'relations': list(relations)}, **more)


def damage(amount, kind='spell', target='target', **more):
    return dict({'op': 'damage', 'target': target, 'amount': amount, 'damageType': kind}, **more)


def status(id, amount, polarity='negative', target='target', dispel=True, **more):
    return dict({'op': 'status', 'target': target, 'id': id, 'amount': amount, 'polarity': polarity, 'dispel': dispel},
                **more)


def anims(prepare, release=None, recover='idle', fallback='cast', channel=None):
    a = {'prepare': prepare, 'release': release or prepare, 'recover': recover, 'fallback': fallback}
    if channel:
        a['channel'] = channel
    return a


def bind(id, effect_id, event, anchor='target', **more):
    return dict({'id': id, 'effect': effect_id, 'event': event, 'anchor': anchor}, **more)


ABILITIES = {}


def ability(hero, key, doc, icon=True):
    aid = f'ability.lanes.{hero}.{key}'
    doc = dict({'id': aid}, **doc)
    if icon:
        doc['presentation'] = dict({'icon': f'asset.icons.defense-of-the-forest.{hero}-{key}'}, **doc['presentation'])
    ABILITIES[aid] = (f'abilities/heroes/{hero}/{key}.json', doc)
    return aid


STUN_LOOK = lambda sid: bind('stunned', STUNNED, 'statusApplied', lifetime='status', statusId=sid)  # noqa: E731


def silkbow():
    h, e = 'silkbow', silkbow_effects()
    q = ability(h, 'chill-darts', {
        'activation': 'targeted',
        'ranks': ranks(slow=[-160, -320, -480, -640]),
        'targeting': unit_aim(9),
        'cast': cast(0, 0, 12, 0),
        'onRelease': [],
        'weaponCast': {'bonus': 0, 'weapon': 'projectile', 'status': 'chill'},
        'autocast': {'intervalTicks': 10, 'enabledByDefault': True},
        'statuses': [status('chill', ticks(1.5), rankedModifiers={'moveSpeedPermille': rp('slow')})],
        'presentation': {'animations': anims('attack', fallback='attack'), 'effects': [
            bind('loose', e['chill-cast'], 'released', 'caster'),
            bind('hit', e['chill-hit'], 'statusApplied', statusId='chill'),
            bind('chilled', e['chilled'], 'statusApplied', lifetime='status', statusId='chill')]},
    })
    w = ability(h, 'web-gust', {
        'activation': 'targeted',
        'delivery': {'kind': 'line', 'speed': 28, 'length': fcells(900), 'width': fcells(125)},
        'ranks': ranks(silence=[ticks(3), ticks(4), ticks(5), ticks(6)], cooldown=[ticks(19), ticks(17), ticks(15), ticks(13)]),
        'targeting': point_aim(cells(900)),
        'cast': cast(10, 8, 90, rp('cooldown')),
        'onRelease': [
            status('hushed', rp('silence'), silence=True),
            {'op': 'pull', 'target': 'target', 'amount': 450, 'toward': 'caster', 'away': True, 'durationTicks': 12},
        ],
        'presentation': {'animations': anims('gust'), 'push': 4, 'effects': [
            bind('cast', e['gust-cast'], 'released', 'caster'),
            bind('wave', e['gust-wave'], 'projectile', durationFrom='delivery'),
            bind('hit', e['gust-hit'], 'statusApplied', statusId='hushed'),
            bind('silenced', SILENCED, 'statusApplied', lifetime='status', statusId='hushed')]},
    })
    cone = query(15, arcDegrees=50)
    eq = ability(h, 'fan-of-needles', {
        'activation': 'targeted',
        'ranks': ranks(arrow=[500, 625, 750, 875], mana=[50, 70, 90, 110], cooldown=[ticks(26), ticks(24), ticks(22), ticks(20)]),
        'targeting': point_aim(15, radius=1),
        'cast': cast(8, 8, rp('mana'), rp('cooldown'), channel={'waves': 4, 'intervalTicks': 17}),
        'onRelease': [
            damage(0, 'hero', query=cone, scale={'source': 'caster', 'stat': 'attackDamage', 'permille': rp('arrow')}),
            status('pinned', ticks(1.25), query=cone, modifiers={'moveSpeedPermille': -300}),
        ],
        'presentation': {'animations': anims('volley', channel='volley'), 'effects': [
            bind('volley', e['volley'], 'wave'),
            bind('hit', e['needle-hit'], 'damaged'),
            bind('chilled', e['chilled'], 'statusApplied', lifetime='status', statusId='pinned')]},
    })
    r = ability(h, 'hunters-eye', {
        'activation': 'passive',
        'ranks': ranks(damage=[15, 25, 35], haste=[150, 250, 350], pierce=[60, 70, 80]),
        'targeting': SELF,
        'cast': PASSIVE_CAST,
        'onRelease': [],
        'triggers': [
            {'id': 'watch', 'event': 'interval', 'intervalTicks': 10, 'operations': [
                {'op': 'branch',
                 'condition': {'kind': 'count', 'query': query(cells(400)), 'filter': {'heroes': True},
                               'comparison': 'eq', 'value': 0},
                 'then': [status('hunt', 12, 'positive', 'caster', False, rankedModifiers={'damage': rp('damage'),
                                                                                            'attackSpeedPermille': rp('haste')},
                                 combatModifiers={'trueStrike': True})],
                 'else': [{'op': 'removeStatus', 'target': 'caster', 'amount': 1, 'statuses': ['hunt']}]}]},
            {'id': 'pierce', 'event': 'weaponHit', 'whileStatus': 'hunt', 'chancePermille': 500,
             'operations': [damage(rp('pierce'))]},
        ],
        'presentation': {'animations': anims('idle', fallback='idle'), 'effects': [
            bind('hunt', e['hunt'], 'statusApplied', lifetime='status', statusId='hunt'),
            bind('pierce', e['needle-hit'], 'damaged')]},
    })
    return [q, w, eq, r], {
        q: {'preference': 'enemy', 'intervalTicks': 20},
        w: {'preference': 'enemy', 'intervalTicks': 20},
        eq: {'preference': 'enemy', 'intervalTicks': 30},
    }


def veil_wasp():
    h, e = 'veil-wasp', veil_wasp_effects()
    q = ability(h, 'stinger-throw', {
        'activation': 'targeted',
        'delivery': {'kind': 'projectile', 'speed': 17},
        'ranks': ranks(range=[cells(700), cells(850), cells(1000), cells(1150)], share=[300, 450, 600, 750],
                       slowed=[ticks(1.0), ticks(1.4), ticks(1.8), ticks(2.2)],
                       cooldown=[ticks(6), ticks(5.5), ticks(5), ticks(4.5)]),
        'targeting': unit_aim(rp('range')),
        'cast': cast(12, 8, 30, rp('cooldown')),
        'onRelease': [
            damage(65, 'hero', scale={'source': 'caster', 'stat': 'attackDamage', 'permille': rp('share')}),
            status('stung', rp('slowed'), modifiers={'moveSpeedPermille': -500}),
        ],
        'presentation': {'animations': anims('throw'), 'effects': [
            bind('flight', e['stinger-flight'], 'projectile', durationFrom='delivery'),
            bind('hit', e['stinger-hit'], 'impact'),
            bind('stung', e['stung'], 'statusApplied', lifetime='status', statusId='stung')]},
    })
    w = ability(h, 'dart-strike', {
        'activation': 'targeted',
        'ranks': ranks(haste=[700, 800, 900, 1000], mana=[35, 40, 45, 50],
                       cooldown=[ticks(11), ticks(9), ticks(7), ticks(5)]),
        'targeting': unit_aim(cells(1000), ('enemy', 'ally')),
        'cast': cast(10, 4, rp('mana'), rp('cooldown')),
        'onRelease': [
            {'op': 'teleport', 'target': 'caster', 'amount': 5, 'destination': 'target', 'preserveOffset': False},
            status('frenzy', ticks(2), 'positive', 'caster', rankedModifiers={'attackSpeedPermille': rp('haste')}),
        ],
        'presentation': {'animations': anims('dash'), 'effects': [
            bind('out', e['dart-out'], 'released', 'caster'),
            bind('in', e['dart-in'], 'teleported'),
            bind('line', e['dart-line'], 'teleported', 'caster'),
            bind('frenzy', e['frenzy'], 'statusApplied', lifetime='status', statusId='frenzy')]},
    })
    eq = ability(h, 'haze', {
        'activation': 'targeted',
        'ranks': ranks(evasion=[200, 300, 400, 500], cooldown=[ticks(60), ticks(55), ticks(50), ticks(45)]),
        'innate': [status('blur', 0, 'positive', 'caster', False, lifetime='untilDeath',
                          combatModifiers={'evasionPermille': rp('evasion')})],
        'targeting': SELF,
        'cast': cast(0, 4, 50, rp('cooldown')),
        'onRelease': [status('unseen', ticks(25), 'positive', 'caster', False, minimapHidden=True)],
        'presentation': {'animations': anims('cast'), 'effects': [
            bind('cast', e['haze-cast'], 'released', 'caster'),
            bind('veil', e['veiled'], 'statusApplied', lifetime='status', statusId='unseen'),
            bind('evade', e['evade'], 'evaded')]},
    })
    r = ability(h, 'death-sting', {
        'activation': 'passive',
        'ranks': ranks(multiplier=[2000, 3250, 4500]),
        'targeting': SELF,
        'cast': PASSIVE_CAST,
        'onRelease': [],
        'combatModifiers': {'critical': {'chancePermille': 170, 'multiplierPermille': rp('multiplier')}},
        'presentation': {'animations': anims('attack', fallback='attack'), 'push': 14, 'effects': [
            bind('sting', e['death-sting'], 'criticalStrike')]},
    })
    return [q, w, eq, r], {
        q: {'preference': 'enemy', 'intervalTicks': 20},
        w: {'preference': 'enemy', 'intervalTicks': 30},
        eq: {'preference': 'enemy', 'intervalTicks': 40, 'threatRadius': 14},
    }


STONE = 'unit.lanes.groundbreaker-rift-stone'


def echo(record, blow):
    """`blow` only when the slam struck someone of `record` (no empty, zero-damage echo)."""
    return {'op': 'branch', 'condition': {'kind': 'result', 'id': record, 'stat': 'count', 'comparison': 'gte', 'value': 1},
            'then': [blow], 'else': [{'op': 'mana', 'target': 'caster', 'amount': 0}]}


def groundbreaker():
    h, e = 'groundbreaker', groundbreaker_effects()
    length = cells(1400)
    strip = query(length, width=fcells(112))
    q = ability(h, 'rift', {
        'activation': 'targeted',
        'ranks': ranks(blow=[110, 170, 230, 290], stun=[ticks(0.8), ticks(1.0), ticks(1.2), ticks(1.4)],
                       mana=[120, 130, 140, 150], cooldown=[ticks(21), ticks(19), ticks(17), ticks(15)]),
        'targeting': point_aim(length, radius=1),
        'cast': cast(20, 12, rp('mana'), rp('cooldown')),
        'onRelease': [
            damage(rp('blow'), query=strip),
            status('stunned', rp('stun'), query=strip, stun=True),
            {'op': 'summon', 'target': 'point', 'amount': 8, 'definition': STONE, 'durationTicks': ticks(6.5),
             'line': True, 'radius': length, 'maxActive': 16, 'replace': False, 'grants': ['bedrock']},
        ],
        'statuses': [status('bedrock', 0, 'positive', dispel=False, lifetime='untilDeath',
                            modifiers={'invulnerable': True}, spellImmunity='all')],
        'presentation': {'animations': anims('rift'), 'push': 7, 'effects': [
            bind('rift', e['rift'], 'released'),
            bind('hit', e['rift-hit'], 'damaged'),
            STUN_LOOK('stunned')]},
    })
    w = ability(h, 'totem-blow', {
        'activation': 'targeted',
        'ranks': ranks(bonus=[1000, 2000, 3000, 4000], mana=[35, 40, 45, 50]),
        'targeting': SELF,
        'cast': cast(10, 6, rp('mana'), ticks(5)),
        'onRelease': [status('totem', ticks(14), 'positive', 'caster', True, combatModifiers={'attackBonus': {
            'amount': 0, 'manaCost': 0, 'weapon': 'melee', 'blockedBySilence': False,
            'scale': {'source': 'caster', 'stat': 'attackDamage', 'permille': rp('bonus')}}})],
        'triggers': [{'id': 'spent', 'event': 'weaponHit', 'whileStatus': 'totem', 'operations': [
            {'op': 'removeStatus', 'target': 'caster', 'amount': 1, 'statuses': ['totem']}]}],
        'presentation': {'animations': anims('cast'), 'push': 12, 'effects': [
            bind('cast', e['totem-cast'], 'released', 'caster'),
            bind('totem', e['totem'], 'statusApplied', lifetime='status', statusId='totem'),
            bind('blow', e['totem-hit'], 'enhancedHit')]},
    })
    eq = ability(h, 'tremor', {
        'activation': 'passive',
        'ranks': ranks(blow=[70, 90, 110, 130], stun=[ticks(1.0), ticks(1.1), ticks(1.2), ticks(1.3)]),
        'targeting': SELF,
        'cast': PASSIVE_CAST,
        'onRelease': [],
        'triggers': [{'id': 'aftershock', 'event': 'released', 'operations': [
            status('jolt', 4, 'positive', 'caster', False),
            damage(rp('blow'), query=query(cells(300))),
            status('stunned', rp('stun'), query=query(cells(300)), stun=True)]}],
        'presentation': {'animations': anims('idle', fallback='idle'), 'push': 5, 'effects': [
            bind('ring', e['tremor'], 'statusApplied', statusId='jolt'),
            bind('hit', e['tremor-hit'], 'damaged'),
            STUN_LOOK('stunned')]},
    })
    slam = query(cells(600))
    r = ability(h, 'quake-echo', {
        'activation': 'targeted',
        'ranks': ranks(slam=[100, 140, 180], echo=[55000, 80000, 105000], heroEcho=[110000, 160000, 210000],
                       mana=[145, 205, 265]),
        'targeting': SELF,
        'cast': cast(8, 16, rp('mana'), ticks(110)),
        'onRelease': [
            damage(rp('slam'), query=slam, filter={'heroes': True}, record='heroes'),
            damage(rp('slam'), query=slam, filter={'heroes': False}, record='others'),
            echo('heroes', damage(0, query=slam, scale={'source': 'result', 'id': 'heroes', 'stat': 'count', 'permille': rp('heroEcho')})),
            echo('others', damage(0, query=slam, scale={'source': 'result', 'id': 'others', 'stat': 'count', 'permille': rp('echo')})),
        ],
        'presentation': {'animations': anims('quake'), 'push': 12, 'effects': [
            bind('slam', e['quake-echo'], 'released', 'caster'),
            bind('echo', e['echo-hit'], 'damaged')]},
    })
    return [q, w, eq, r], {
        q: {'preference': 'enemy', 'intervalTicks': 20},
        w: {'preference': 'enemy', 'intervalTicks': 20, 'threatRadius': 4},
        r: {'preference': 'enemy', 'intervalTicks': 20},
    }


def titan_horn():
    h, e = 'titan-horn', titan_horn_effects()
    area = query(cells(255), 'target')
    q = ability(h, 'hurled-mace', {
        'activation': 'targeted',
        'delivery': {'kind': 'projectile', 'speed': 14},
        'ranks': ranks(blow=[80, 160, 240, 320], stun=[ticks(1.4), ticks(1.6), ticks(1.8), ticks(2.0)],
                       mana=[110, 115, 120, 125], cooldown=[ticks(18), ticks(16), ticks(14), ticks(12)]),
        'targeting': unit_aim(cells(600)),
        'cast': cast(12, 10, rp('mana'), rp('cooldown')),
        'onRelease': [damage(rp('blow'), query=area), status('stunned', rp('stun'), query=area, stun=True)],
        'presentation': {'animations': anims('throw'), 'push': 9, 'effects': [
            bind('flight', e['mace-flight'], 'projectile', durationFrom='delivery'),
            bind('impact', e['mace-impact'], 'impact'),
            STUN_LOOK('stunned')]},
    })
    w = ability(h, 'sweep', {
        'activation': 'passive',
        'ranks': ranks(share=[400, 550, 700, 850]),
        'targeting': SELF,
        'cast': PASSIVE_CAST,
        'onRelease': [],
        'combatModifiers': {'cleave': {'damagePermille': rp('share'), 'radius': 5, 'arcDegrees': 120, 'maxTargets': 8}},
        'presentation': {'animations': anims('attack', fallback='attack'), 'effects': [
            bind('cleave', e['cleave'], 'cleaved')]},
    })
    eq = ability(h, 'rally-cry', {
        'activation': 'targeted',
        'ranks': ranks(armour=[6, 9, 12, 15], stride=[80, 120, 160, 200],
                       cooldown=[ticks(36), ticks(32), ticks(28), ticks(24)]),
        'targeting': SELF,
        'cast': cast(10, 10, 60, rp('cooldown')),
        'onRelease': [status('rallied', ticks(7), 'positive', query=query(cells(900), relations=('ally',), allowSelf=True),
                             filter={'heroes': True},
                             rankedModifiers={'armor': rp('armour'), 'moveSpeedPermille': rp('stride')})],
        'presentation': {'animations': anims('roar'), 'effects': [
            bind('cry', e['rally-cry'], 'released', 'caster'),
            bind('rallied', e['rallied'], 'statusApplied', lifetime='status', statusId='rallied')]},
    })
    r = ability(h, 'titan-might', {
        'activation': 'targeted',
        'ranks': ranks(bonus=[1000, 1500, 2000], mana=[100, 150, 200],
                       cooldown=[ticks(110), ticks(105), ticks(100)]),
        'targeting': SELF,
        'cast': cast(12, 10, rp('mana'), rp('cooldown')),
        'onRelease': [status('might', ticks(25), 'positive', 'caster', False, combatModifiers={'attackBonus': {
            'amount': 0, 'manaCost': 0, 'weapon': 'melee', 'blockedBySilence': False,
            'scale': {'source': 'caster', 'stat': 'attackDamage', 'permille': rp('bonus')}}})],
        'presentation': {'animations': anims('cast'), 'push': 10, 'effects': [
            bind('cast', e['might-cast'], 'released', 'caster'),
            bind('might', e['might'], 'statusApplied', lifetime='status', statusId='might')]},
    })
    # The rally's sound is the war cry itself (no sound event fits): drop the placeholder.
    EFFECTS[e['rally-cry']][1]['layers'] = [l for l in EFFECTS[e['rally-cry']][1]['layers'] if l['shape'] != 'sound'] + [
        sound('asset.audio.spells.radiant-chime', 0.6, 0.6)]
    return [q, w, eq, r], {
        q: {'preference': 'enemy', 'intervalTicks': 20},
        eq: {'preference': 'enemy', 'intervalTicks': 30, 'threatRadius': 10},
        r: {'preference': 'enemy', 'intervalTicks': 20, 'threatRadius': 6},
    }


def stormfly():
    h, e = 'stormfly', stormfly_effects()
    q = ability(h, 'forked-spark', {
        'activation': 'targeted',
        'delivery': {'kind': 'chain', 'bounces': rp('jumps'), 'radius': cells(500), 'intervalTicks': 10, 'retentionPermille': 1000},
        'ranks': ranks(blow=[90, 120, 150, 180], jumps=[5, 7, 9, 15], mana=[80, 85, 90, 95]),
        'targeting': unit_aim(cells(850)),
        'cast': cast(14, 8, rp('mana'), 64),
        'onRelease': [damage(rp('blow'))],
        'presentation': {'animations': anims('spark'), 'effects': [
            bind('cast', e['spark-cast'], 'released', 'caster'),
            bind('hop', e['spark-hop'], 'impact')]},
    })
    w = ability(h, 'skybolt', {
        'activation': 'targeted',
        'ranks': ranks(blow=[125, 200, 275, 350], mana=[125, 130, 135, 140],
                       cooldown=[ticks(6), ticks(5.5), ticks(5), ticks(4.5)]),
        'targeting': unit_aim(cells(700)),
        'cast': cast(16, 8, rp('mana'), rp('cooldown')),
        'onRelease': [damage(rp('blow')), status('struck', 8, stun=True),
                      {'op': 'vision', 'id': 'sight', 'target': 'target', 'amount': ticks(4.5), 'radius': cells(750),
                       'ignoreTerrain': True, 'detectInvisible': True, 'endsWithCaster': False}],
        'presentation': {'animations': anims('cast'), 'push': 8, 'effects': [
            bind('cast', e['skybolt-cast'], 'released', 'caster'),
            bind('bolt', e['skybolt'], 'damaged')]},
    })
    eq = ability(h, 'charged-air', {
        'activation': 'passive',
        'ranks': ranks(share=[40, 60, 80, 100]),
        'targeting': SELF,
        'cast': PASSIVE_CAST,
        'onRelease': [],
        'triggers': [{'id': 'static', 'event': 'released', 'operations': [
            status('charge', 4, 'positive', 'caster', False),
            damage(0, query=query(cells(900)), scale={'source': 'recipient', 'stat': 'health', 'permille': rp('share')})]}],
        'presentation': {'animations': anims('idle', fallback='idle'), 'effects': [
            bind('charge', e['charge'], 'statusApplied', statusId='charge'),
            bind('shock', e['charge-hit'], 'damaged')]},
    })
    r = ability(h, 'thunderfall', {
        'activation': 'targeted',
        'ranks': ranks(blow=[300, 400, 500], mana=[225, 325, 425], cooldown=[ticks(130), ticks(125), ticks(120)]),
        'targeting': SELF,
        'cast': cast(16, 16, rp('mana'), rp('cooldown')),
        'onRelease': [damage(rp('blow'), query=query(4096), filter={'heroes': True})],
        'presentation': {'animations': anims('call'), 'push': 10, 'effects': [
            bind('call', e['thunderfall-call'], 'released', 'caster'),
            bind('strike', e['thunderfall'], 'damaged')]},
    })
    return [q, w, eq, r], {
        q: {'preference': 'enemy', 'intervalTicks': 20},
        w: {'preference': 'enemy', 'intervalTicks': 20},
        r: {'preference': 'enemy', 'intervalTicks': 40},
    }


def undertow():
    h, e = 'undertow', undertow_effects()
    q = ability(h, 'splash', {
        'activation': 'targeted',
        'delivery': {'kind': 'projectile', 'speed': 36},
        'ranks': ranks(blow=[110, 160, 210, 260], armour=[-4, -5, -6, -7], mana=[90, 100, 110, 120]),
        'targeting': unit_aim(cells(650)),
        'cast': cast(12, 10, rp('mana'), ticks(12)),
        'onRelease': [damage(rp('blow')),
                      status('soaked', ticks(4), modifiers={'moveSpeedPermille': -400}, rankedModifiers={'armor': rp('armour')})],
        'presentation': {'animations': anims('splash'), 'push': 6, 'effects': [
            bind('flight', e['splash-flight'], 'projectile', durationFrom='delivery'),
            bind('impact', e['splash-impact'], 'impact'),
            bind('soaked', e['soaked'], 'statusApplied', lifetime='status', statusId='soaked')]},
    })
    w = ability(h, 'hard-shell', {
        'activation': 'passive',
        'ranks': ranks(block=[18, 36, 54, 72], threshold=[600, 550, 500, 450]),
        'targeting': SELF,
        'cast': PASSIVE_CAST,
        'onRelease': [],
        'combatModifiers': {'block': {'chancePermille': 1000, 'amount': rp('block')}},
        'triggers': [{'id': 'shed', 'event': 'damaged', 'threshold': rp('threshold'), 'operations': [
            {'op': 'dispel', 'target': 'caster', 'amount': 0, 'damageType': 'spell', 'polarity': 'negative'}]}],
        'presentation': {'animations': anims('idle', fallback='idle'), 'effects': [
            bind('cleanse', e['shell-cleanse'], 'dispelled')]},
    })
    around = query(cells(375))
    eq = ability(h, 'clamp-smash', {
        'activation': 'targeted',
        'ranks': ranks(blow=[75, 120, 165, 210], weak=[-300, -400, -500, -600], mana=[30, 40, 50, 60],
                       cooldown=[ticks(7), ticks(6), ticks(5), ticks(4)]),
        'targeting': SELF,
        'cast': cast(16, 10, rp('mana'), rp('cooldown')),
        'onRelease': [damage(rp('blow'), 'hero', query=around, scale={'source': 'caster', 'stat': 'attackDamage', 'permille': 1000}),
                      status('feeble', ticks(6), query=around, rankedModifiers={'damagePermille': rp('weak')})],
        'presentation': {'animations': anims('smash'), 'push': 8, 'effects': [
            bind('smash', e['clamp-smash'], 'released', 'caster'),
            bind('feeble', e['feeble'], 'statusApplied', lifetime='status', statusId='feeble')]},
    })
    ring_ = query(cells(1250))
    r = ability(h, 'pond-surge', {
        'activation': 'targeted',
        'ranks': ranks(blow=[250, 350, 450], stun=[ticks(2.4), ticks(2.6), ticks(2.8)], mana=[150, 225, 325],
                       cooldown=[ticks(150), ticks(140), ticks(130)]),
        'targeting': SELF,
        'cast': cast(12, 16, rp('mana'), rp('cooldown')),
        'onRelease': [damage(rp('blow'), query=ring_), status('stunned', rp('stun'), query=ring_, stun=True)],
        'presentation': {'animations': anims('smash'), 'push': 14, 'effects': [
            bind('surge', e['pond-surge'], 'released', 'caster'),
            bind('hit', e['surge-hit'], 'damaged'),
            STUN_LOOK('stunned')]},
    })
    return [q, w, eq, r], {
        q: {'preference': 'enemy', 'intervalTicks': 20},
        eq: {'preference': 'enemy', 'intervalTicks': 20},
        r: {'preference': 'enemy', 'intervalTicks': 20},
    }


# ---------------------------------------------------------------------------------------
# Words (D112: short and snappy)

TEXT = {
    'silkbow': ('Silkbow', 'Ranged carry. Chills, silences and rains needles.', {
        'chill-darts': ('Chill Darts', 'Attacks slow the target.'),
        'web-gust': ('Web Gust', 'A gust of silk. Silences and knocks back enemies.'),
        'fan-of-needles': ('Fan of Needles', 'Looses volleys of needles in a cone. Hit enemies are slowed.'),
        'hunters-eye': ("Hunter's Eye", 'Bonus damage and attack speed, and attacks never miss, while no enemy hero is near.'),
    }),
    'veil-wasp': ('Veil Wasp', 'Assassin. Strikes from the haze, kills in one blow.', {
        'stinger-throw': ('Stinger Throw', 'Throws a stinger. Deals damage and slows.'),
        'dart-strike': ('Dart Strike', 'Blinks to a unit. Attacks faster for 2 seconds.'),
        'haze': ('Haze', 'Evades attacks. Active: vanishes from enemy minimaps.'),
        'death-sting': ('Death Sting', 'Attacks may strike for massive critical damage.'),
    }),
    'groundbreaker': ('Groundbreaker', 'Initiator. Splits the earth and stuns crowds.', {
        'rift': ('Rift', 'Splits the ground in a line. Damages, stuns and walls off the way.'),
        'totem-blow': ('Totem Blow', 'The next attack deals bonus damage.'),
        'tremor': ('Tremor', 'Casting a spell stuns and damages nearby enemies.'),
        'quake-echo': ('Quake Echo', 'Slams the ground. Each nearby enemy echoes more damage.'),
    }),
    'titan-horn': ('Titan Horn', 'Brawler. Stuns, cleaves and hits like a landslide.', {
        'hurled-mace': ('Hurled Mace', 'Throws a mace. Damages and stuns enemies where it lands.'),
        'sweep': ('Sweep', 'Attacks cleave enemies in front.'),
        'rally-cry': ('Rally Cry', 'Nearby allied heroes gain armour and move speed.'),
        'titan-might': ('Titan Might', 'Greatly increases attack damage.'),
    }),
    'stormfly': ('Stormfly', 'Caster. Calls lightning on every foe.', {
        'forked-spark': ('Forked Spark', 'Lightning that jumps between enemies.'),
        'skybolt': ('Skybolt', 'A bolt from the sky. Damages, stuns briefly and reveals.'),
        'charged-air': ('Charged Air', 'Casting a spell damages nearby enemies by a share of their health.'),
        'thunderfall': ('Thunderfall', 'Strikes every enemy hero on the map.'),
    }),
    'undertow': ('Undertow', 'Tank. Weakens foes and stuns them all.', {
        'splash': ('Splash', 'A gush of water. Damages, slows and lowers armour.'),
        'hard-shell': ('Hard Shell', 'Blocks attack damage. Sheds debuffs after taking enough damage.'),
        'clamp-smash': ('Clamp Smash', 'Smashes nearby enemies. They deal less damage.'),
        'pond-surge': ('Pond Surge', 'Water bursts out around him. Damages and stuns all enemies.'),
    }),
}

# ---------------------------------------------------------------------------------------
# Kits: Dota's attributes (base, gain), base damage and armour, ranges in cells.

MELEE_BODY = 'unit.ants.marshal'
RANGED_BODY = 'unit.ants.royal-alchemist'
DEATH = {'sound': 'sound.combat.death-large', 'on': 'death'}


def kits():
    return {
        'silkbow': {'body': RANGED_BODY, 'base': [24, 0],
                    'combat': {'range': fcells(625), 'projectile': {'speed': round(1250 / R)},
                               'attack': {'windupTicks': 26, 'recoveryTicks': 12, 'rangeBuffer': 0.375}},
                    'speed': 7.6, 'modelScale': 4.6,
                    'attributes': {'primary': 'agi', 'str': [18, 2.2], 'agi': [21, 2.9], 'int': [15, 1.4]},
                    'presentation': {'projectile': 'effect.weapon.arrow', 'projectileSocket': 'socket_hand_l',
                                     'launchEffect': 'effect.weapons.thorn-flight', 'impactEffect': 'effect.weapons.splinter-hit',
                                     'castContact': 0.64, 'sounds': [{'sound': 'sound.combat.pierce', 'on': 'impact'}, DEATH]}},
        'veil-wasp': {'body': MELEE_BODY, 'base': [25, 1],
                      'combat': {'attack': {'windupTicks': 12, 'recoveryTicks': 14, 'rangeBuffer': 0.3}},
                      'speed': 8.3, 'modelScale': 4.6,
                      'attributes': {'primary': 'agi', 'str': [19, 2.0], 'agi': [21, 3.4], 'int': [15, 1.7]},
                      'presentation': {'impactEffect': 'effect.ants.kit.hit-sting', 'castContact': 0.31,
                                       'sounds': [{'sound': 'sound.combat.blade', 'on': 'impact'}, DEATH]}},
        'groundbreaker': {'body': MELEE_BODY, 'base': [30, 2],
                          'combat': {'attack': {'windupTicks': 19, 'recoveryTicks': 14, 'rangeBuffer': 0.3}},
                          'speed': 8.3, 'modelScale': 4.7,
                          'attributes': {'primary': 'str', 'str': [22, 3.7], 'agi': [12, 1.4], 'int': [18, 2.1]},
                          'presentation': {'impactEffect': 'effect.ants.kit.hit-heavy', 'castContact': 0.41,
                                           'sounds': [{'sound': 'sound.combat.blunt', 'on': 'impact'}, DEATH]}},
        'titan-horn': {'body': MELEE_BODY, 'base': [40, 1],
                       'combat': {'attack': {'windupTicks': 16, 'recoveryTicks': 14, 'rangeBuffer': 0.3}},
                       'speed': 8.4, 'modelScale': 4.7,
                       'attributes': {'primary': 'str', 'str': [23, 3.2], 'agi': [21, 2.0], 'int': [16, 1.3]},
                       'presentation': {'impactEffect': 'effect.ants.kit.hit-heavy', 'castContact': 0.36,
                                        'sounds': [{'sound': 'sound.combat.blade', 'on': 'impact'}, DEATH]}},
        'stormfly': {'body': RANGED_BODY, 'base': [29, 1],
                     'combat': {'range': fcells(380), 'projectile': {'speed': round(1100 / R)},
                                'attack': {'windupTicks': 25, 'recoveryTicks': 12, 'rangeBuffer': 0.375}},
                     'speed': 8.4, 'modelScale': 4.6,
                     'attributes': {'primary': 'int', 'str': [19, 2.1], 'agi': [11, 1.2], 'int': [22, 3.4]},
                     'presentation': {'projectile': None, 'projectileSocket': 'socket_hand_r',
                                      'launchEffect': 'effect.beetles.weapons.arc', 'impactEffect': 'effect.beetles.weapons.arc-impact',
                                      'castContact': 0.28, 'sounds': [{'sound': 'sound.combat.spark', 'on': 'impact'}, DEATH]}},
        'undertow': {'body': MELEE_BODY, 'base': [29, 1],
                     'combat': {'attack': {'windupTicks': 24, 'recoveryTicks': 14, 'rangeBuffer': 0.3}},
                     'speed': 8.1, 'modelScale': 4.7,
                     'attributes': {'primary': 'str', 'str': [22, 3.5], 'agi': [15, 1.5], 'int': [18, 1.7]},
                     'presentation': {'impactEffect': 'effect.ants.kit.hit-heavy', 'castContact': 0.44,
                                      'sounds': [{'sound': 'sound.combat.blunt', 'on': 'impact'}, DEATH]}},
    }


def rift_stone():
    return {'id': STONE, 'model': 'asset.models.environment.wood-grave-rock-spire-a',
            'icon': 'asset.icons.defense-of-the-forest.groundbreaker-rift',
            'body': {'maxHp': 1000, 'armor': 0, 'armorType': 'structure'},
            'dimensions': {'radius': 1.1, 'height': 3.0, 'formationSpacing': 2.4},
            'modelScale': 1.5, 'vision': 2, 'level': 1, 'supplyCost': 0, 'selectable': False,
            'unitNature': 'mechanical', 'behaviorSets': [], 'behaviors': {},
            'presentation': {'effects': [{'effect': 'effect.lanes.groundbreaker.rift-stone', 'state': 'always'}]}}


def write(path, doc):
    full = os.path.join(PACKAGE, path)
    os.makedirs(os.path.dirname(full), exist_ok=True)
    with open(full, 'w') as f:
        json.dump(doc, f, indent=2, ensure_ascii=False)
        f.write('\n')


def main():
    heroes = {'silkbow': silkbow, 'veil-wasp': veil_wasp, 'groundbreaker': groundbreaker,
              'titan-horn': titan_horn, 'stormfly': stormfly, 'undertow': undertow}
    all_kits = kits()
    os.makedirs(KITS, exist_ok=True)
    for key, make in heroes.items():
        ids, ai = make()
        kit = dict(all_kits[key], abilities=ids, ai=ai)
        with open(os.path.join(KITS, key + '.json'), 'w') as f:
            json.dump(kit, f, indent=1)
            f.write('\n')
        name, description, abilities = TEXT[key]
        words = {f'unit.lanes.{key}.name': name, f'unit.lanes.{key}.description': description}
        if key == 'groundbreaker':
            words[f'{STONE}.name'] = 'Rift Stone'
            words[f'{STONE}.description'] = 'Torn-up rock. Blocks the way.'
        for aid in ids:
            n, d = abilities[aid.split('.')[-1]]
            words[f'{aid}.name'] = n
            words[f'{aid}.description'] = d
        write(f'text/en/hero-{key}.json', dict(sorted(words.items())))
    stone = rift_stone()
    write('units/summons/groundbreaker-rift-stone.json', stone)
    for path, doc in ABILITIES.values():
        write(path, doc)
    for path, doc in EFFECTS.values():
        write(path, doc)
    print(len(ABILITIES), 'abilities,', len(EFFECTS), 'effects')


if __name__ == '__main__':
    main()
