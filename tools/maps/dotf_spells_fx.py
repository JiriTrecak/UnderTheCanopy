"""Graph-effect building blocks for Defense of the Forest's hero spells (D113, D115).

Each layer is a chain of authoring nodes from its Spawner to its renderer, as in
tools/effects/showcase.py; the functions here are the recurring roles of skill
canopy-effect-design (flash, shock ring, ground glow and decal, sparks, motes, columns,
flames, smoke, debris, beams, trails), parametrised by colour, size and timing. Textures are
the shipped `asset.effects.fx.*` and `asset.effects.vfx.*` greyscale primitives; colour
lives in the gradients. Units: metres, seconds; sizes are full widths.
"""

FX = 'asset.effects.fx.'
VFX = 'asset.effects.vfx.'


def keys(*pairs):
    """A curve or gradient: (t, value) pairs, values numbers or lists."""
    return {'keys': [{'t': t, 'v': v if isinstance(v, list) else [v]} for t, v in pairs]}


def layer(id, name, *chain):
    """A layer: `chain` is (kind, settings[, node id]) in flow order, wired out -> in. A
    ('life', s) step sets the Spawner's life; an Emit's id is the event others listen to."""
    nodes, wires = [], []
    for i, step in enumerate(chain):
        kind, settings = step[0], step[1]
        if kind == 'life':
            nodes[0]['inputs']['life'] = settings
            continue
        nid = step[2] if len(step) > 2 and step[2] else '%s%d' % (kind, i)
        nodes.append({'id': nid, 'kind': kind, 'at': [0.0, i * 150.0], 'inputs': dict(settings)})
        if len(nodes) > 1:
            wires.append({'from': '%s.out' % nodes[-2]['id'], 'to': '%s.in' % nid})
    for n in nodes:
        if not n['inputs']:
            del n['inputs']
    return {'id': id, 'name': name, 'graph': {'nodes': nodes, 'wires': wires}}


def effect(id, name, description, ticks, graphs, legacy=(), loop=False):
    return {'id': id, 'name': name, 'description': description, 'durationTicks': ticks,
            'loop': loop, 'layers': list(legacy), 'graphs': graphs}


# Spawners ------------------------------------------------------------------------------
def burst(count, time=0.0, ends=None, fade=0.0):
    s = {'mode': 'burst', 'count': count, 'time': time}
    if ends:
        s['ends'], s['fade'] = ends, fade
    return ('spawner', s)


def stream(rate, duration=0.0, delay=0.0, ends=None, fade=0.0, curve=None):
    s = {'mode': 'stream', 'rate': rate, 'duration': duration, 'delay': delay}
    if ends:
        s['ends'], s['fade'] = ends, fade
    if curve:
        s['rateCurve'] = keys(*curve)
    return ('spawner', s)


def on(layer_id, event, spray=0.0, rate=20.0, curve=None):
    s = {'mode': 'event', 'layer': layer_id, 'event': event}
    if spray:
        s['spray'], s['rate'] = spray, rate
    if curve:
        s['rateCurve'] = keys(*curve)
    return ('spawner', s)


def life(lo, hi=None):
    return ('life', [lo, lo if hi is None else hi])


# Birth and motion ----------------------------------------------------------------------
def at(y=0.0, shape='point', follow=None, **more):
    s = dict({'shape': shape, 'offset': [0.0, y, 0.0]}, **more)
    if follow:
        s['follow'] = follow
    return ('shape', s)


def launch(direction='outward', speed=(2, 4), angle=None, axis=None, inherit=None):
    s = {'direction': direction, 'speed': list(speed)}
    if angle is not None:
        s['angle'] = angle
    if axis is not None:
        s['axis'] = list(axis)
    if inherit is not None:
        s['inherit'] = inherit
    return ('launch', s)


def physics(gravity=0.0, drag=0.0, wind=None):
    s = {'gravity': [0, gravity, 0], 'drag': drag}
    if wind:
        s['wind'] = list(wind)
    return ('physics', s)


def turbulence(strength=3.0, scale=2.0, speed=1.0):
    return ('turbulence', {'strength': strength, 'scale': scale, 'speed': speed})


def orbit(lo, hi=None):
    return ('orbit', {'speed': [lo, lo if hi is None else hi]})


def path(frm='emitter', to='target', from_offset=(0, 0, 0), to_offset=(0, 0, 0), arc=0.0, progress=None):
    s = {'from': frm, 'fromOffset': list(from_offset), 'to': to, 'toOffset': list(to_offset), 'arc': arc}
    if progress:
        s['progress'] = keys(*progress)
    return ('path', s)


def beam(amplitude=0.0, waves=1.0, speed=1.0, jitter=0.0, ends=None):
    """`ends` (from, to) raises the line's ends from the units' feet to their bodies (metres up)."""
    s = {'fromOffset': [0.0, float(ends[0]), 0.0], 'toOffset': [0.0, float(ends[1]), 0.0]} if ends else {}
    s.update({'amplitude': amplitude, 'waves': waves, 'speed': speed, 'jitter': jitter})
    return ('beam', s)


def bounce(restitution=0.3, friction=0.6, hit='bounce'):
    return ('bounce', {'restitution': restitution, 'friction': friction, 'onHit': hit})


def emit(when, name=None, count=(1, 1), interval=0.1, chance=1.0):
    s = {'when': when, 'count': list(count), 'interval': interval, 'chance': chance}
    return ('emit', s, name)


# Appearance ----------------------------------------------------------------------------
def size(curve, lo=1.0, hi=None, stretch=0.0):
    s = {'size': [lo, lo if hi is None else hi], 'curve': keys(*curve)}
    if stretch:
        s['stretch'] = stretch
    return ('sizeOverLife', s)


def colour(gradient, lo=1.0, hi=None, shift=(0.0, 0.0, 0.0), hue=0.0):
    s = {'gradient': keys(*gradient), 'brightness': [lo, lo if hi is None else hi], 'shift': list(shift)}
    if hue:
        s['hue'] = hue
    return ('colourOverLife', s)


def spin(lo=0.0, hi=360.0, slo=0.0, shi=None):
    return ('spin', {'angle': [lo, hi], 'speed': [slo, slo if shi is None else shi]})


def flipbook(**s):
    return ('flipbook', s)


FLIP = ('flipbook', {})
LOOP = ('flipbook', {'play': 'rate', 'fps': 30, 'start': 'random'})
ATLAS4 = ('flipbook', {'columns': 2, 'rows': 2, 'last': 3, 'play': 'random'})


# The fx primitives carry their shape in brightness (alpha is 1): an alpha-blended layer
# takes the shipped soft shapes whose coverage is in alpha instead.
ALPHA_SHAPES = {'soft-dot-tight': VFX + 'mote', 'pin-dot': VFX + 'mote', 'soft-dot-wide': VFX + 'mote',
                'soft-disc': VFX + 'mote', 'swirl': VFX + 'vortex', 'swirl-blur': VFX + 'vortex'}


def board(texture, blend='additive', facing='camera', soft=0.0, axis=None):
    if blend == 'alpha' and texture in ALPHA_SHAPES:
        texture = ALPHA_SHAPES[texture]
    tex = texture if texture.startswith('asset.') else FX + texture
    s = {'texture': tex, 'blend': blend, 'facing': facing, 'soft': soft}
    if axis:
        s['axis'] = list(axis)
    return ('billboard', s)


def ground(texture, soft=0.4, blend='additive'):
    return board(texture, blend=blend, facing='ground', soft=soft)


def ribbon(texture='soft-dot-tight', blend='additive', tiling=1.0):
    tex = texture if texture.startswith('asset.') else FX + texture
    return ('ribbon', {'texture': tex, 'blend': blend, 'tiling': tiling})


# Colour ramps (linear RGBA keys over life) ---------------------------------------------
def hot(c, peak=0.12, mid=0.45, cool=0.25):
    """Fast attack to `c`, decaying to a deep tail: a flash or spark ramp."""
    r, g, b = c
    return [(0, [0, 0, 0, 0]), (peak, [r, g, b, 1]), (mid, [r * 0.7, g * 0.55, b * 0.6, 0.8]),
            (1, [r * cool, g * cool * 0.4, b * cool * 0.6, 0])]


def soft(c, peak=0.3, alpha=1.0):
    """Rise to `c` and fade out evenly: glows, motes, haze."""
    r, g, b = c
    return [(0, [0, 0, 0, 0]), (peak, [r, g, b, alpha]), (1, [r * 0.4, g * 0.4, b * 0.4, 0])]


def hold(c, alpha=1.0, fade_in=0.15, fade_out=0.8):
    r, g, b = c
    return [(0, [r, g, b, 0]), (fade_in, [r, g, b, alpha]), (fade_out, [r, g, b, alpha]), (1, [r, g, b, 0])]


def late(c):
    """Peaks late: gathering, imploding."""
    r, g, b = c
    return [(0, [0, 0, 0, 0]), (0.75, [r, g, b, 1]), (1, [r * 1.3, g * 1.3, b * 1.3, 0])]


def matter(c, alpha=0.6, peak=0.15, end=None):
    """An alpha-blended body (smoke, blood, dust): appears, then thins."""
    e = end or c
    return [(0, [c[0], c[1], c[2], 0]), (peak, [c[0], c[1], c[2], alpha]), (1, [e[0], e[1], e[2], 0])]


FIRE_HOT = [(0, [0, 0, 0, 0]), (0.06, [2.0, 1.2, 0.6, 1]), (0.3, [1.4, 0.45, 0.08, 0.8]), (1, [0.3, 0.02, 0, 0])]
FIRE = [(0, [0, 0, 0, 0]), (0.12, [1.6, 0.75, 0.3, 1]), (0.45, [1.2, 0.32, 0.05, 0.8]), (1, [0.35, 0.03, 0, 0])]
EMBER = [(0, [0, 0, 0, 0]), (0.1, [1.6, 0.9, 0.35, 1]), (0.6, [1.1, 0.3, 0.03, 1]), (1, [0.4, 0.04, 0, 0])]
WHITE_HOT = [(0, [0, 0, 0, 0]), (0.06, [3.0, 2.8, 2.4, 1]), (0.3, [2.4, 1.6, 0.8, 0.9]), (0.7, [1.5, 0.6, 0.15, 0.6]), (1, [0.6, 0.1, 0.0, 0])]
FIRE_IN_OUT = [(0, [1, 0.95, 0.9, 0]), (0.25, [1, 0.95, 0.9, 1]), (0.75, [1, 0.92, 0.85, 1]), (1, [1, 0.85, 0.75, 0])]
SMOKE_DARK = [(0, [0.3, 0.2, 0.14, 0]), (0.2, [0.13, 0.11, 0.1, 0.45]), (0.6, [0.12, 0.11, 0.11, 0.28]), (1, [0.12, 0.12, 0.12, 0])]
TWINKLE = [(0, 0.0), (0.2, 1.0), (0.45, 0.4), (0.7, 1.0), (1, 0.0)]
POP = [(0, 0.2), (0.12, 1.0), (1, 0.6)]
BUMP = [(0, 0.0), (0.2, 1.0), (1, 0.0)]
FLAT = [(0, 1.0), (1, 1.0)]
GROW = [(0, 0.15), (0.35, 0.85), (1, 1.0)]

# Palettes (linear RGB, above 1 glows)
FROST = (0.55, 1.0, 1.6)
FROST_WHITE = (1.5, 1.8, 2.2)
FROST_DEEP = (0.2, 0.45, 1.1)
STEEL = (1.35, 1.4, 1.55)
CRIMSON = (1.6, 0.18, 0.12)
BLOOD = (0.32, 0.02, 0.03)
GOLD = (1.4, 1.05, 0.45)
ORCHID = (1.25, 0.8, 1.45)
VIOLET = (0.75, 0.5, 1.4)
ROT = (0.7, 0.28, 0.75)
ROT_DARK = (0.09, 0.05, 0.08)
SILK = (1.6, 1.55, 1.45)
ORANGE = (1.6, 0.6, 0.15)
SUN = (2.4, 1.9, 1.3)
DUST = (0.42, 0.36, 0.3)


# Roles ---------------------------------------------------------------------------------
def flash(id, c, w, y=1.5, t=0.3, tex='burst-flash', shift=(0, 0.1, 2.5), time=0.0, follow=None):
    """The instant: the brightest pixel, gone before anything else peaks."""
    return layer(id, 'Flash', burst(1, time), life(t), at(y, follow=follow), size(POP, w),
                 colour(hot(c, 0.1), shift=shift), spin(), board(tex))


def shock(id, c, w, y=0.4, t=0.45, tex='ring-clean', start=0.1, shift=(0, 0.2, 2.5), time=0.0, follow=None):
    """A ground ring growing out to `w` metres across."""
    return layer(id, 'Shock ring', burst(1, time), life(t), at(y, follow=follow),
                 size([(0, start), (0.4, 0.85), (1, 1.0)], w), colour(hot(c, 0.08), shift=shift),
                 spin(), ground(tex, 0.5))


def smear(id, c, w, rate=26, dur=0.35, t=0.32, y=0.45, tex='ring-wispy', time=0.0):
    return layer(id, 'Smear rings', stream(rate, dur, time), life(t), at(y), size([(0, 0.15), (1, 1.0)], w),
                 colour(soft(c, 0.2), 0.5, 1.0, (0, 0.1, 0.8)), spin(), ground(tex, 0.5))


def pool(id, c, w, t=0.8, y=0.3, n=1, time=0.0, bright=(0.2, 0.35), follow=None):
    """Light thrown on the ground."""
    return layer(id, 'Ground glow', burst(n, time), life(t * 0.8, t), at(y, follow=follow),
                 size([(0, 0.4), (0.3, 1.0), (1, 1.1)], w), colour(soft(c, 0.25), *bright),
                 ground('soft-disc', 0.5))


def decal(id, c, w, t=1.6, y=0.25, tex='bloom-sigil', spin_speed=0.0, time=0.0, shift=(0, 0.15, 1.2), alpha=1.0, blend='additive'):
    """The mark that outlasts the burst."""
    return layer(id, 'Ground mark', burst(1, time), life(t), at(y), size([(0, 0.3), (0.12, 1.0), (1, 1.05)], w),
                 colour([(0, [0, 0, 0, 0]), (0.06, [c[0], c[1], c[2], alpha]), (0.4, [c[0] * 0.6, c[1] * 0.6, c[2] * 0.6, alpha * 0.8]), (1, [0, 0, 0, 0])], shift=shift),
                 spin(0, 360, spin_speed), ground(tex, 0.4, blend))


def scorch(id, w, t=2.5, y=0.05, alpha=0.75, time=0.0):
    return layer(id, 'Scorch', burst(1, time), life(t), at(y), size([(0, 0.6), (0.1, 1.0), (1, 1.0)], w),
                 colour([(0, [1, 1, 1, 0]), (0.08, [1, 1, 1, alpha]), (0.7, [1, 1, 1, alpha]), (1, [1, 1, 1, 0])]),
                 spin(), board('ground-scorch', blend='alpha', facing='ground', soft=0.2))


def shade(id, w, t=1.4, y=0.2, alpha=0.4, c=(0.04, 0.03, 0.05), time=0.0):
    """Darkens the ground under a big spell so its light reads."""
    return layer(id, 'Darkened ground', burst(1, time), life(t), at(y), size([(0, 0.5), (0.2, 1.0), (1, 1.05)], w),
                 colour(matter(c, alpha, 0.15)), board('soft-disc', blend='alpha', facing='ground', soft=0.3))


def sparks(id, c, n, speed=(10, 18), t=(0.3, 0.7), y=1.2, r=0.4, g=-12.0, drag=2.0, w=(0.4, 0.8),
           stretch=0.05, shape='sphere', direction='outward', angle=None, time=0.0, bright=(1.0, 4.0),
           shift=(0, 0.2, 3.0), tex='pin-dot', follow=None):
    kw = {'radius': r, 'fill': 'surface'}
    return layer(id, 'Sparks', burst(n, time), life(*t), at(y, shape, follow=follow, **kw),
                 launch(direction, speed, angle), physics(g, drag),
                 size([(0, 0.4), (0.07, 1.0), (1, 0.0)], *w, stretch=stretch), colour(hot(c, 0.08), *bright, shift),
                 board(tex, facing='velocity'))


def motes(id, c, rate, dur, t=(0.8, 1.6), y=1.5, r=2.0, rise=2.5, drag=1.0, w=(0.2, 0.6), time=0.0,
          speed=(0.5, 2.0), shape='sphere', inner=0.3, turb=2.0, orbit_speed=None, tex='pin-dot',
          bright=(1.0, 4.0), shift=(0, 0.15, 2.0), ends=None, fade=0.4, follow=None, n=None):
    sp = burst(n, time, ends, fade) if n else stream(rate, dur, time, ends, fade)
    chain = [sp, life(*t), at(y, shape, follow=follow, radius=r, inner=inner), launch('outward', speed),
             physics(rise, drag)]
    if turb:
        chain.append(turbulence(turb, 2.0, 1.0))
    if orbit_speed:
        chain.append(orbit(*orbit_speed))
    chain += [size(TWINKLE, *w), colour(soft(c, 0.2), *bright, shift), spin(), board(tex)]
    return layer(id, 'Motes', *chain)


def column(id, c, rate, dur, r=0.8, speed=(25, 45), t=(0.3, 0.5), w=(0.8, 1.6), stretch=0.1, time=0.0,
           rise=15.0, tex='soft-beam-thin', bright=(0.6, 1.6), shift=(0, 0.1, 2.0), y=0.3, inner=0.0, follow=None, ramp=None):
    return layer(id, 'Column', stream(rate, dur, time), life(*t),
                 ('shape', dict({'shape': 'cylinder', 'radius': r, 'height': 0.3, 'inner': inner, 'offset': [0, y, 0]},
                                **({'follow': follow} if follow else {}))),
                 launch('up', speed), physics(rise), size([(0, 1.0), (1, 0.5)], *w, stretch=stretch),
                 colour(ramp or hot(c, 0.1), *bright, shift), board(tex, facing='velocity'))


def flames(id, rate, dur, r=1.5, h=0.6, speed=(6, 14), t=(0.6, 1.0), w=(2.0, 3.5), time=0.0, y=0.0, angle=20,
           grad=FIRE, bright=(0.4, 0.9), lift=7.0, drag=1.6, tex='fire-loop', follow=None):
    shape = {'shape': 'cylinder', 'radius': r, 'height': h, 'offset': [0, y, 0]}
    if follow:
        shape['follow'] = follow
    return layer(id, 'Flames', stream(rate, dur, time), life(*t), ('shape', shape),
                 launch('cone', speed, angle), physics(lift, drag), size([(0, 0.5), (0.35, 1.0), (1, 0.7)], *w),
                 colour(grad, *bright, (0, 0.25, 0.3)), spin(-15, 15), LOOP, board(tex, soft=1.0))


def smoke(id, rate, dur, r=1.5, y=1.5, speed=(2, 5), t=(1.4, 2.2), w=(2.5, 5.0), time=0.0, grad=SMOKE_DARK,
          lift=2.0, drag=0.6, first=14, angle=25, shape='cylinder'):
    return layer(id, 'Smoke', stream(rate, dur, time), life(*t),
                 ('shape', {'shape': shape, 'radius': r, 'height': 0.6, 'offset': [0, y, 0]}),
                 launch('cone', speed, angle), physics(lift, drag), turbulence(1.2, 2.0, 0.6),
                 size([(0, 0.5), (1, 1.0)], *w), spin(0, 360, -25, 25),
                 ('flipbook', {'first': first, 'last': 63}), colour(grad), board('fire-smoke', blend='alpha', soft=1.0))


def debris(id, n, speed=(6, 11), t=(0.9, 1.5), y=0.6, r=0.6, w=(0.3, 0.6), c=(0.35, 0.3, 0.28), angle=45, time=0.0):
    return layer(id, 'Debris', burst(n, time), life(*t), at(y, 'sphere', radius=r),
                 launch('cone', speed, angle), physics(-26, 0.3), bounce(0.3, 0.7),
                 size([(0, 1.0), (0.85, 1.0), (1, 0.0)], *w), colour(matter(c, 1.0, 0.02, c)),
                 spin(0, 360, -700, 700), ATLAS4, board(VFX + 'chunk', blend='alpha'))


def splash(id, n, c=BLOOD, speed=(6, 12), t=(0.5, 0.9), y=1.4, r=0.3, w=(0.35, 0.7), angle=60, time=0.0,
           axis=None, g=-30.0):
    """Droplets thrown out that fall and darken (alpha, never glowing)."""
    return layer(id, 'Droplets', burst(n, time), life(*t), at(y, 'sphere', radius=r),
                 launch('cone', speed, angle, axis), physics(g, 0.4),
                 size([(0, 0.6), (0.15, 1.0), (1, 0.5)], *w, stretch=0.04),
                 colour(matter(c, 0.95, 0.05, (c[0] * 0.5, c[1] * 0.5, c[2] * 0.5))),
                 board('soft-dot-tight', blend='alpha', facing='velocity'))


def splat(id, w, c=BLOOD, t=3.0, alpha=0.7, time=0.0):
    return layer(id, 'Splat', burst(1, time), life(t), at(0.06), size([(0, 0.3), (0.06, 1.0), (1, 1.05)], w),
                 colour([(0, [c[0], c[1], c[2], 0]), (0.04, [c[0], c[1], c[2], alpha]), (0.75, [c[0], c[1], c[2], alpha * 0.8]), (1, [c[0], c[1], c[2], 0])]),
                 spin(), board('ground-scorch', blend='alpha', facing='ground', soft=0.15))


def light(id, c, reach, height=1.5, intensity=8.0, ticks=16, start=0):
    """A legacy point light layer (at most 8 render at once)."""
    return {'id': id, 'enabled': True, 'shape': 'light', 'startTick': start, 'colour': c, 'accent': c,
            'durationTicks': ticks, 'count': 1, 'size': reach, 'height': height, 'intensity': intensity}


def sound(id, asset, volume=0.8, pitch=1.0, start=0, ticks=60, loop=False, fade_out=4):
    return {'id': id, 'enabled': True, 'startTick': start, 'shape': 'sound',
            'sound': {'asset': asset, 'role': 'audio', 'index': 1, 'volume': volume, 'pitch': pitch, 'loop': loop,
                      'fadeInTicks': 0, 'fadeOutTicks': fade_out, 'referenceDistance': 8, 'maxDistance': 50},
            'colour': '#ffffff', 'accent': '#ffffff', 'durationTicks': ticks, 'count': 1, 'size': 0.5, 'height': 0}


def held(id, name, c, w, y=0.3, t=1.2, rate=None, tex='ring-thick', alpha=1.0, bright=1.0, shift=(0, 0.2, 0.8),
         blend='additive', facing='ground', spin_speed=0.0, follow='emitter', shape=None, axis=None):
    """A sustained piece (a ground mark, a glow, a shell) as overlapping copies that cross-fade,
    each living `t` seconds: it holds as long as the effect plays and fades when it ends."""
    rate = rate or 2.2 / t
    where = shape or at(y, follow=follow)
    grad = [(0, [c[0], c[1], c[2], 0]), (0.3, [c[0], c[1], c[2], alpha]), (0.7, [c[0], c[1], c[2], alpha]),
            (1, [c[0], c[1], c[2], 0])]
    return layer(id, name, stream(rate), life(t * 0.9, t * 1.1), where, size([(0, 0.97), (1, 1.02)], w),
                 colour(grad, bright, bright, shift), spin(0, 360, spin_speed), board(tex, blend=blend, facing=facing, axis=axis,
                                                                                     soft=0.4))


# Night pass (2026-11-23): roles that read at game zoom under the map's night ---------------
WAKE = VFX + 'wake'               # a soft band repeating along a ribbon: trails and beams
SLASH = 'asset.effects.ants.slash'  # a crescent cut


def trail(id, c, w, rate=90, t=(0.3, 0.42), y=0.0, bright=1.3, shift=(0, 0.2, 1.4), name='Trail'):
    """A clean ribbon behind a mover: the wake band along its whole length, thinning as it ages."""
    return layer(id, name, stream(rate), life(*t), at(y), size([(0, 1.0), (0.6, 0.7), (1, 0.0)], w),
                 colour([(0, [c[0], c[1], c[2], 1.0]), (0.5, [c[0] * 0.7, c[1] * 0.6, c[2] * 0.7, 0.8]),
                         (1, [c[0] * 0.25, c[1] * 0.15, c[2] * 0.25, 0])], bright, bright, shift), ribbon(WAKE))


def slashes(id, c, n, w, y=2.0, t=(0.3, 0.42), time=0.0, shift=(0, 0.15, 2.5), spread=None, name='Slashes', hot=2.6):
    """`n` crescent cuts at random angles, flashing white-hot (`hot`) and cooling to `c`. The
    crescent is drawn by its alpha (its colour is white across the whole quad), so it blends
    as matter: crisp on the bright river instead of a glowing square."""
    grad = [(0, [0, 0, 0, 0]), (0.06, [hot, hot * 0.96, hot, 1]), (0.3, [c[0], c[1], c[2], 0.9]), (1, [c[0] * 0.3, c[1] * 0.2, c[2] * 0.3, 0])]
    where = at(y, 'sphere', radius=spread) if spread else at(y)
    return layer(id, name, burst(n, time), life(*t), where, size([(0, 0.4), (0.12, 1.0), (1, 1.12)], w * 0.8, w),
                 colour(grad, 1.0, 1.6, shift), spin(0, 360), board(SLASH, blend='alpha'))


def warn_ring(id, c, w, t, y=0.3, tex='ring-thick', bright=1.0, shift=(0, 0.25, 1.8)):
    """The exact edge of an area about to be struck: fades in, holds, flares at the end."""
    grad = [(0, [0, 0, 0, 0]), (0.2, [c[0] * 0.7, c[1] * 0.7, c[2] * 0.7, 0.8]), (0.85, [c[0] * 1.2, c[1] * 1.2, c[2] * 1.2, 1]), (1, [0, 0, 0, 0])]
    return layer(id, 'Edge', burst(1), life(t), at(y), size([(0, 1.15), (0.2, 1.0), (1, 1.0)], w), colour(grad, bright, bright, shift),
                 spin(0, 360, 25), ground(tex, 0.4))
