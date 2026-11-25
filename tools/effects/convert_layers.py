"""Converts effects written in the old fixed layer shapes (ring, glow, billboard,
particles, light, sound, missile, ribbon, beam, pillar, mesh, burst, streaks, rain,
wavefront) into effect graph layers (D113, D115) that play the same, and their sound
layers into sound events (D97).

    python3 tools/effects/convert_layers.py <package dir> [<package dir> ...] [--status ids.json]

Rewrites every effect file under each package's `effects/` that has old layers: each
enabled layer becomes one graph layer (two for a missile with a trail or rain with
splashes), written before the effect's own graph layers (`graphs`, as effects kept them
until 2026-11-24), all of them under `layers`; disabled layers are dropped. The effect
generators (`founding.py`, `glass_road.py`, `hollow_brood.py`) write their lights through
`converted`.
Each sound layer's clip becomes a sound event under the package's `sounds/effects/`.
`--status` names a JSON file whose `status` list holds the effects bound only for as long
as a status lasts: the old player froze such layers at their start and held them, and so
do their graphs (`sustain`). Prints what it could not carry over exactly.
"""
import decimal
import json
import re
import math
import os
import sys

TICK = 0.025
ROTATION_TO_PLANE = -90.0  # old ground quads face +x at rotation 0; graph planes face −z


def sec(ticks):
    return ticks * TICK


def linear(hex_colour):
    h = hex_colour.lstrip('#')
    out = []
    for i in range(3):
        c = int(h[i * 2:i * 2 + 2], 16) / 255.0
        out.append(c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4)
    return out


def r6(x):
    return float('%.6g' % x)


def keys(points):
    """[(t, [values])] as a graph curve, merging keys at the same time."""
    out = []
    for t, v in points:
        k = {'t': r6(t), 'v': [r6(x) for x in v]}
        if out and abs(out[-1]['t'] - k['t']) < 1e-9:
            out[-1] = k
        else:
            out.append(k)
    return {'keys': out}


def sample_keys(old_keys, t):
    """An old curve (`at`, `value`) at t: held outside, linear between."""
    if not old_keys:
        return 1.0
    if t <= old_keys[0]['at']:
        return old_keys[0]['value']
    for a, b in zip(old_keys, old_keys[1:]):
        if t <= b['at']:
            k = (t - a['at']) / max(b['at'] - a['at'], 1e-6)
            return a['value'] + (b['value'] - a['value']) * k
    return old_keys[-1]['value']


def sample_colour_keys(old_keys, t):
    if not old_keys:
        return [1.0, 1.0, 1.0]
    lin = [(k['at'], linear(k['colour'])) for k in old_keys]
    if t <= lin[0][0]:
        return lin[0][1]
    for (ta, a), (tb, b) in zip(lin, lin[1:]):
        if t <= tb:
            k = (t - ta) / max(tb - ta, 1e-6)
            return [a[i] + (b[i] - a[i]) * k for i in range(3)]
    return lin[-1][1]


def envelope(t):
    """The old player's fade in and out over a layer's life."""
    return min(t * 12.0 + 0.2, 1.0) * max(1.0 - t, 0.0) ** 1.2


def bounce(t):
    if t < 1 / 2.75:
        return 7.5625 * t * t
    if t < 2 / 2.75:
        t -= 1.5 / 2.75
        return 7.5625 * t * t + 0.75
    if t < 2.5 / 2.75:
        t -= 2.25 / 2.75
        return 7.5625 * t * t + 0.9375
    t -= 2.625 / 2.75
    return 7.5625 * t * t + 0.984375


def pulse(p, age):
    """An old pulse (`periodTicks`, `min`, `max`, `easing`, `phase`) at `age` seconds."""
    if not p:
        return 1.0
    period = sec(max(p['periodTicks'], 1))
    phase = ((age / period + p.get('phase', 0.0)) % 1.0 + 1.0) % 1.0
    tri = 1.0 - abs(phase * 2.0 - 1.0)
    e = p['easing']
    if e == 'sine':
        eased = (1.0 - math.cos(phase * math.tau)) / 2.0
    elif e == 'bounce':
        eased = bounce(tri)
    else:
        eased = tri * tri * (3.0 - 2.0 * tri)
    return p['min'] + (p['max'] - p['min']) * eased


def times(duration, extra=()):
    """Key times over a life of `duration` seconds dense enough for the envelope's knee and
    for pulses (`extra`: their periods)."""
    n = 32
    for period in extra:
        n = max(n, int(math.ceil(duration / max(period, 1e-3) * 16)))
    n = min(n, 160)
    ts = {i / n for i in range(n + 1)}
    ts |= {1 / 15, 0.02, 0.04, 0.96, 0.98, 0.99}
    return sorted(ts)


class Layer:
    """One graph layer being built: a chain of authoring nodes and value nodes."""

    def __init__(self, lid, old):
        self.id = lid
        self.old = old
        self.nodes = []
        self.wires = []
        self.extra = {}

    def node(self, nid, kind, **inputs):
        n = {'id': nid, 'kind': kind}
        clean = {k: v for k, v in inputs.items() if v is not None}
        if clean:
            n['inputs'] = clean
        self.nodes.append(n)
        return nid

    def drive(self, value_id, kind, target, setting, **inputs):
        self.node(value_id, kind, **inputs)
        self.wires.append({'from': value_id + '.value', 'to': '%s.%s' % (target, setting)})

    def graph(self):
        chain = [n for n in self.nodes if n['kind'] not in VALUE_NODES]
        wires = [{'from': a['id'] + '.out', 'to': b['id'] + '.in'} for a, b in zip(chain, chain[1:])]
        return {'nodes': self.nodes, 'wires': wires + self.wires}

    def placement(self, effect_loop, persistent):
        o = self.old
        out = {'id': self.id}
        if o.get('name'):
            out['name'] = o['name']
        if o.get('startTick'):
            out['startTick'] = o['startTick']
        if o.get('anchor') == 'source':
            out['anchor'] = 'source'
        out['follow'] = bool(o.get('follow', False))
        off = o.get('offset')
        if off and any(off[k] for k in 'xyz'):
            out['offset'] = off
        if persistent:
            out['sustain'] = True
        out.update(self.extra)
        out['graph'] = self.graph()
        return out


VALUE_NODES = {'randomRange', 'curveOverLife', 'curveOverTime', 'gradientOverLife', 'particleValue'}


def draw_order(L):
    """Where the old player drew a layer: sprites adding light (0), covering sprites (1),
    cones adding light (2) and covering (3), strips (4); layers that draw nothing first."""
    kinds = {n['kind']: n.get('inputs', {}) for n in L.nodes}
    if 'ribbon' in kinds:
        return 4
    b = kinds.get('billboard')
    if b is None:
        return 0
    covers = b.get('blend') == 'alpha' or 'additive' in kinds.get('shading', {})
    return (2 if b.get('facing') == 'column' else 0) + (1 if covers else 0)


class Converter:
    def __init__(self, status_only):
        self.status_only = status_only
        self.notes = []
        self.sounds = []

    def note(self, effect, layer, what):
        self.notes.append('%s/%s: %s' % (effect['id'], layer['id'], what))

    # Shared pieces --------------------------------------------------------------------

    def life(self, effect, l, persistent):
        """The Spawner of a layer drawn as one particle for its whole life (or held while
        its cue lasts), repeating every period of a looping effect."""
        if persistent:
            return dict(mode='burst', count=1, life=[1e6, 1e6], ends='effect')
        dur = sec(max(l['durationTicks'], 1))
        spawner = dict(mode='burst', count=1, life=[dur, dur])
        if effect.get('loop'):
            spawner['every'] = sec(max(effect['durationTicks'], 1))
        return spawner

    def texture(self, l, mask):
        t = l.get('texture')
        if t:
            if t.get('index', 1) != 1:
                self.note(self.current, l, 'texture image %d drawn as image 1' % t['index'])
            return t['asset']
        return 'asset.effects.fx.' + mask if mask else ''

    def motion(self, l):
        return l.get('motion') or {}

    def size_and_opacity(self, L, l, persistent, base_size, grow, rise_ok=True):
        """Size over life, Colour over life and Spin of a one-particle layer: the old
        envelope (or `opacityOverLife`), growth (or `scaleOverLife`), pulses and spin."""
        m = self.motion(l)
        dur = sec(max(l['durationTicks'], 1))
        periods = [sec(m[k]['periodTicks']) for k in ('scale', 'opacity') if m.get(k)]
        colour = linear(l['colour'])
        intensity = l.get('intensity')
        intensity = (0.18 if l['shape'] == 'pillar' else 1.0) if intensity is None else intensity
        op_curve = l.get('opacityOverLife')
        sc_curve = l.get('scaleOverLife')
        if persistent:
            env = sample_keys(op_curve, 0.0) if op_curve else 1.0
            scale = sample_keys(sc_curve, 0.0) if sc_curve else 1.0
            size = base_size * scale
            L.node('size', 'sizeOverLife', size=[r6(size), r6(size)])
            if m.get('scale'):
                p = m['scale']
                period = sec(max(p['periodTicks'], 1))
                ts = times(period)
                L.drive('pulse-size', 'curveOverTime', 'size', 'size',
                        curve=keys([(t, [size * pulse(p, t * period)]) for t in ts]), period=r6(period))
            alpha = env * intensity
            L.node('colour', 'colourOverLife', gradient=keys([(0, colour + [alpha]), (1, colour + [alpha])]))
            if m.get('opacity'):
                p = m['opacity']
                period = sec(max(p['periodTicks'], 1))
                ts = times(period)
                L.drive('pulse-opacity', 'curveOverTime', 'colour', 'opacity',
                        curve=keys([(t, [pulse(p, t * period)]) for t in ts]), period=r6(period))
        else:
            ts = times(dur, periods)
            sizes, alphas = [], []
            for t in ts:
                age = t * dur
                scale = sample_keys(sc_curve, t) if sc_curve else grow(t)
                scale *= pulse(m.get('scale'), age)
                env = sample_keys(op_curve, t) if op_curve else envelope(t)
                sizes.append((t, [base_size * scale]))
                alphas.append((t, colour + [env * pulse(m.get('opacity'), age) * intensity]))
            L.node('size', 'sizeOverLife', curve=keys(sizes))
            L.node('colour', 'colourOverLife', gradient=keys(alphas))
        if m.get('rotation'):
            r = m['rotation']
            sign = -1.0 if r['direction'] == 'clockwise' else 1.0
            return r6(r.get('phaseDegrees', 0.0)), r6(sign * 360.0 / sec(max(r['periodTicks'], 1)))
        return 0.0, 0.0

    def spin(self, L, angle, speed, ground):
        angle = angle + (ROTATION_TO_PLANE if ground else 0.0)
        if angle or speed:
            L.node('spin', 'spin', angle=[angle, angle], speed=[speed, speed])

    def billboard(self, L, l, texture, ground, soft_default, blend=None, **extra):
        soft = l.get('soft', 0.0 if ground else soft_default)
        b = dict(texture=texture or None,
                 blend=blend or ('alpha' if l.get('blend') == 'normal' else 'additive'),
                 facing='ground' if ground else extra.pop('facing', None),
                 soft=r6(soft), core=r6(min(max(l.get('core', 0.0), 0.0), 1.0)) or None)
        b.update(extra)
        L.node('draw', 'billboard', **b)

    def flipbook(self, L, l, over_life_default=False):
        f = l.get('flipbook')
        if not f or not l.get('texture'):
            return
        frames = max(f['frames'], 1)
        over_life = f.get('overLife', over_life_default)
        node = dict(columns=max(f['columns'], 1), rows=max(f['rows'], 1), first=f['firstFrame'],
                    last=f['firstFrame'] + frames - 1)
        if over_life:
            node['play'] = 'life'
            node['loops'] = 1
        else:
            node['play'] = 'rate'
            node['fps'] = r6(1.0 / sec(max(f['frameTicks'], 1)))
        node['repeat'] = {'once': 'once', 'loop': 'loop', 'ping-pong': 'pingpong'}[f['mode']]
        if f.get('randomStart'):
            node['start'] = 'random'
        if f.get('blend'):
            node['blend'] = 'on'
        L.node('frames', 'flipbook', **node)

    # Shapes -----------------------------------------------------------------------------

    def quad(self, effect, l, persistent):
        """Billboard, glow and ring: one quad over the layer's life."""
        L = Layer(l['id'], l)
        shape = l['shape']
        textured = bool(l.get('texture'))
        orientation = l.get('orientation')
        flat_untextured = shape in ('ring', 'glow') and orientation != 'camera'
        ground = (textured and orientation == 'ground') or (not textured and flat_untextured)
        mask = {'ring': 'mask-ring', 'glow': 'mask-glow'}.get(shape, 'mask-disc')
        # Untextured masks have radius `size`; textured quads are `size` wide.
        base = l['size'] * (1.0 if textured else 2.0)
        aspect = l.get('length', 1.0) if shape == 'billboard' else 1.0
        if shape == 'ring':
            grow = (lambda t: 1.0) if persistent else (lambda t: 0.55 + t * 0.6)
        elif shape == 'glow':
            grow = (lambda t: 1.0) if persistent else (lambda t: 0.85 + t * 0.2)
        else:
            grow = lambda t: 1.0  # noqa: E731
        L.node('spawn', 'spawner', **self.life(effect, l, persistent))
        L.node('at', 'shape', shape='point', offset=[0, r6(l['height']), 0])
        if shape == 'billboard' and not persistent:
            L.node('rise', 'launch', direction='up', speed=[r6(0.15 / sec(max(l['durationTicks'], 1)))] * 2)
        angle, speed = self.size_and_opacity(L, l, persistent, base, grow)
        if not textured and shape == 'billboard' and l.get('blend') == 'normal':
            # The old disc covered as 1 − (1 − a)²; additive discs added twice.
            self.note(effect, l, 'an untextured covering disc approximated')
        if not textured and shape == 'billboard' and l.get('blend') != 'normal':
            for n in L.nodes:
                if n['kind'] == 'colourOverLife':
                    n['inputs']['gradient'] = keys([(k['t'], k['v'][:3] + [k['v'][3] * 2.0]) for k in n['inputs']['gradient']['keys']])
        self.spin(L, angle, speed, ground)
        self.flipbook(L, l)
        self.billboard(L, l, self.texture(l, None if textured else mask), ground, 0.4,
                       aspect=r6(aspect) if aspect != 1.0 else None)
        return [L]

    def particles(self, effect, l, persistent, ride):
        e = l['emitter']
        L = Layer(l['id'], {**l, 'offset': None} if ride else l)
        dur = sec(max(l['durationTicks'], 1))
        life = sec(max(e['lifetimeTicks'], 1))
        if e['mode'] == 'burst':
            spawn = dict(mode='burst', count=l['count'], life=[r6(life), r6(life)])
            if effect.get('loop') and not persistent:
                spawn['every'] = r6(sec(max(effect['durationTicks'], 1)))
        else:
            rate = e['rate']
            # The old player's ring of `count` slots: a birth past it took the oldest's place.
            limit = l['count'] if rate * life > l['count'] + 0.5 else None
            sustained = persistent or (effect.get('loop') and l['durationTicks'] >= effect['durationTicks'])
            if effect.get('loop') and not sustained:
                self.note(effect, l, 'a stream restarting every period runs on')
            spawn = dict(mode='stream', rate=r6(rate), duration=0 if sustained else r6(dur),
                         life=[r6(life), r6(life)], limit=limit)
        L.node('spawn', 'spawner', **spawn)
        at = self.ride_offset(l, ride)
        shape = dict(shape='point', offset=at)
        if e['spawnRadius'] > 0:
            shape = dict(shape='disc', radius=r6(e['spawnRadius']), offset=at)
            if e.get('spawnInner'):
                shape['inner'] = r6(e['spawnInner'])
        L.node('at', 'shape', **shape)
        d = e['direction']
        n = math.sqrt(d['x'] ** 2 + d['y'] ** 2 + d['z'] ** 2) or 1.0
        axis = [r6(d['x'] / n), r6(d['y'] / n), r6(d['z'] / n)] if n else [0, 1, 0]
        if e['speed'] > 0:
            v = e['speedVariation']
            launch = dict(direction='cap', axis=axis, angle=r6(2 * e['coneDegrees']),
                          speed=[r6(e['speed'] * (1 - v)), r6(e['speed'] * (1 + v))])
            if e.get('coneInnerDegrees'):
                launch['inner'] = r6(2 * e['coneInnerDegrees'])
            if e.get('space') == 'world' and e.get('inheritVelocity'):
                launch['inherit'] = r6(e['inheritVelocity'])
            L.node('launch', 'launch', **launch)
        elif e.get('space') == 'world' and e.get('inheritVelocity'):
            L.node('launch', 'launch', direction='up', speed=[0, 0], inherit=r6(e['inheritVelocity']))
        if e['gravity'] or e['drag']:
            phys = dict(gravity=[0, r6(-e['gravity']), 0], drag=r6(e['drag']))
            if e['drag'] and e['gravity']:
                phys['dragGravity'] = 'off'
            L.node('physics', 'physics', **phys)
        if e.get('turbulence') and e['turbulence']['strength'] > 0:
            t = e['turbulence']
            L.node('swirl', 'turbulence', strength=r6(t['strength']), scale=r6(t['scale']),
                   speed=r6(t['speed']), mode='offset')
        if e.get('orbit') or e.get('pull'):
            deg = math.degrees(e.get('orbit', 0.0))
            L.node('orbit', 'orbit', speed=[r6(deg), r6(deg)], pull=r6(e['pull']) if e.get('pull') else None)
        if e.get('collide') is not None:
            L.node('land', 'bounce', restitution=0, friction=r6(e['collide']['friction']))
        # Size.
        stretch = e.get('stretch') or None
        if e.get('sizeOverLife'):
            size = keys([(k['at'], [k['value']]) for k in e['sizeOverLife']])
        else:
            size = keys([(0, [e['startSize']]), (1, [e['endSize']])])
        L.node('size', 'sizeOverLife', curve=size, stretch=r6(stretch) if stretch else None)
        # Colour and opacity over life.
        ts = {0.0, 1.0}
        for k in e.get('colourOverLife') or []:
            ts.add(k['at'])
        for k in e.get('opacityOverLife') or []:
            ts.add(k['at'])
        fi, fo = e['fadeIn'], e['fadeOut']
        if not e.get('opacityOverLife'):
            if fi > 0:
                ts.add(min(fi, 1.0))
            if fo > 0:
                ts.add(max(1.0 - fo, 0.0))
        intensity = l.get('intensity', 1.0)
        start, end = linear(l['colour']), linear(l['accent'])
        grad = []
        for t in sorted(ts):
            if e.get('colourOverLife'):
                c = sample_colour_keys(e['colourOverLife'], t)
            else:
                c = [start[i] + (end[i] - start[i]) * t for i in range(3)]
            if e.get('opacityOverLife'):
                a = sample_keys(e['opacityOverLife'], t)
            else:
                a = (min(1.0, t / fi) if fi > 0 else 1.0) * (min(1.0, (1.0 - t) / fo) if fo > 0 else 1.0)
            grad.append((t, c + [a * intensity]))
        L.node('colour', 'colourOverLife', gradient=keys(grad))
        ground = l.get('orientation') == 'ground'
        spin = math.degrees(e['spin'])
        L.node('spin', 'spin', angle=[r6(ROTATION_TO_PLANE if ground else 0), r6(360 + (ROTATION_TO_PLANE if ground else 0))],
               speed=[r6(spin), r6(spin)] if spin else None)
        self.flipbook(L, l)
        shading = {}
        if l.get('ramp'):
            shading['ramp'] = keys([(k['at'], linear(k['colour']) + [1.0]) for k in l['ramp']])
        if e.get('heatOverLife'):
            shading['heat'] = keys([(k['at'], [k['value']]) for k in e['heatOverLife']])
        if e.get('erosionOverLife'):
            shading['erosion'] = keys([(k['at'], [k['value']]) for k in e['erosionOverLife']])
            shading['softness'] = r6(e.get('erosionSoftness', 0.1))
        if e.get('additiveOverLife'):
            shading['additive'] = keys([(k['at'], [k['value']]) for k in e['additiveOverLife']])
        if shading:
            L.node('shading', 'shading', **shading)
        if not l.get('texture'):
            self.note(effect, l, 'untextured particles drawn as discs')
        self.billboard(L, l, self.texture(l, 'mask-disc'), ground, 0.4)
        if e.get('space') == 'world':
            L.extra['space'] = 'world'
        if ride:
            L.extra['travel'] = ride['travel']
        return [L]

    def light(self, effect, l, persistent):
        L = Layer(l['id'], l)
        L.node('spawn', 'spawner', **self.life(effect, l, persistent))
        L.node('at', 'shape', shape='point', offset=[0, r6(l['height']), 0])
        intensity = l.get('intensity', 35.0)
        saved = l.get('intensity')
        l['intensity'] = 1.0
        self.size_and_opacity(L, l, persistent, l['size'], lambda t: 1.0)
        if saved is None:
            del l['intensity']
        else:
            l['intensity'] = saved
        L.node('light', 'light', strength=r6(intensity))
        return [L]

    def sound(self, effect, l, persistent, package, path):
        s = l['sound']
        name = os.path.splitext(os.path.relpath(path, os.path.join(package, 'effects')))[0]
        event_id = 'sound.' + effect['id'][len('effect.'):] + '.' + l['id']
        event = {
            'id': event_id,
            'category': 'effect',
            'clips': [s['asset'] if s.get('index', 1) == 1 else '%s' % s['asset']],
            'volume': r6(s['volume']),
            'pitch': r6(s['pitch']),
            'distance': {'reference': r6(s['referenceDistance']), 'max': r6(s['maxDistance'])},
        }
        if s.get('index', 1) != 1:
            self.note(effect, l, 'clip %d of its asset played as clip 1' % s['index'])
        if s['loop']:
            event['loop'] = True
        # The old player faded a sound out over its layer's last ticks, or cut it.
        fade_out = sec(s['fadeOutTicks'])
        event['fade'] = r6(fade_out)
        if s['fadeInTicks']:
            self.note(effect, l, 'a fade-in of %d ticks is left out' % s['fadeInTicks'])
        self.sounds.append((package, os.path.join('effects', name + '-' + l['id'] + '.json'), event))
        L = Layer(l['id'], l)
        if persistent:
            spawn = dict(mode='burst', count=1, life=[1e6, 1e6], ends='effect')
        else:
            # The old player cut the sound at the layer's end, fading out before it.
            life = max(sec(max(l['durationTicks'], 1)) - fade_out, TICK)
            spawn = dict(mode='burst', count=1, life=[r6(life), r6(life)])
            if effect.get('loop'):
                spawn['every'] = r6(sec(max(effect['durationTicks'], 1)))
        L.node('spawn', 'spawner', **spawn)
        L.node('at', 'shape', shape='point', offset=[0, r6(l['height']), 0])
        L.node('play', 'sound', sound=event_id)
        return [L]

    def mesh(self, effect, l, persistent, travel=None):
        m = l['model']
        L = Layer(l['id'], l)
        if travel:
            dur = sec(max(l['durationTicks'], 1))
            L.node('spawn', 'spawner', mode='burst', count=1, life=[r6(dur), r6(dur)])
            L.node('at', 'shape', shape='point', offset=[0, r6(l['height']), 0], follow='emitter')
            L.node('size', 'sizeOverLife', size=[r6(l['size'])] * 2)
            c = linear(l['colour'])
            a = min(l.get('intensity', 1.0), 1.0)
            L.node('colour', 'colourOverLife', gradient=keys([(0, c + [a]), (1, c + [a])]))
        else:
            L.node('spawn', 'spawner', **self.life(effect, l, persistent))
            L.node('at', 'shape', shape='point', offset=[0, r6(l['height']), 0], follow='emitter')
            angle, speed = self.size_and_opacity(L, l, persistent, l['size'], lambda t: 1.0)
            self.spin(L, angle, speed, False)
        if l.get('attachment'):
            self.note(effect, l, 'its socket attachment is left out')
        rot = m.get('rotation') or {'x': 0, 'y': 0, 'z': 0}
        mesh = dict(model=m['asset'], index=m.get('index', 1) if m.get('index', 1) != 1 else None,
                    rotation=[r6(rot['x']), r6(rot['y']), r6(rot['z'])])
        anim = m.get('animation')
        if anim:
            mesh.update(clip=anim['clip'], speed=r6(anim['speed']), loop='on' if anim['loop'] else 'off')
        if travel:
            mesh['facing'] = 'travel'
        L.node('model', 'mesh', **mesh)
        return [L]

    def ride_offset(self, l, ride):
        """Where a layer's particles start: at its height, or on the path of the layer it
        rides, at that layer's height and its own offset from it."""
        height = l['height'] + (ride['height'] if ride else 0.0)
        o = (ride or {}).get('offset')
        if not o or not any(o[k] for k in 'xyz'):
            return [0, r6(height), 0]
        return [r6(o['x']), r6(height + o['y']), r6(o['z'])]

    def travel_of(self, l):
        t = {'durationTicks': max(l['durationTicks'], 1)}
        if l.get('arcHeight'):
            t['arcHeight'] = l['arcHeight']
        return t

    def missile(self, effect, l, persistent):
        out = []
        if l.get('model'):
            [L] = self.mesh(effect, l, persistent, travel=True)
        else:
            L = Layer(l['id'], l)
            dur = sec(max(l['durationTicks'], 1))
            L.node('spawn', 'spawner', mode='burst', count=1, life=[r6(dur), r6(dur)])
            L.node('at', 'shape', shape='point', offset=[0, r6(l['height']), 0], follow='emitter')
            textured = bool(l.get('texture'))
            length = l.get('length', 1.0)
            base = l['size'] * (1.0 if textured else 2.0)
            L.node('size', 'sizeOverLife', size=[r6(base)] * 2)
            c = linear(l['colour'])
            a = l.get('intensity', 1.0)
            L.node('colour', 'colourOverLife', gradient=keys([(0, c + [a]), (1, c + [a])]))
            if textured and length <= 1.01 and l['shape'] == 'missile':
                # A spinning head: eight radians a share of its flight.
                L.node('spin', 'spin', speed=[r6(math.degrees(8.0 / dur))] * 2)
            extra = {}
            if length > 1.01:
                # A tracer: as long as `length` times its width, along its flight.
                extra = {'facing': 'velocity', 'aspect': r6(length)}
            if l['shape'] == 'wavefront':
                if length != 1.0:
                    extra = {'aspect': r6(length)}
                if l.get('orientation') == 'ground':
                    self.note(effect, l, 'a crest on the ground keeps its turn instead of facing its travel')
            self.flipbook(L, l)
            ground = l.get('orientation') == 'ground'
            self.billboard(L, l, self.texture(l, None if textured else 'mask-fresnel'), ground, 0.4, **extra)
            if (l.get('intensity', 1.0)) <= 0:
                # An invisible missile only carries what rides it.
                L.nodes = [n for n in L.nodes if n['kind'] != 'billboard']
        L.extra['travel'] = self.travel_of(l)
        out.append(L)
        if l.get('trail'):
            out.append(self.trail(effect, l))
        return out

    def trail(self, effect, l):
        t = l['trail']
        T = Layer(l['id'] + '-trail', {**l, 'startTick': l.get('startTick', 0), 'name': None})
        life = sec(max(t['durationTicks'], 1))
        rate = max(t['maxPoints'], 2) / life
        T.node('spawn', 'spawner', mode='stream', rate=r6(rate), duration=r6(sec(max(l['durationTicks'], 1))),
               life=[r6(life), r6(life)])
        T.node('at', 'shape', shape='point', offset=[0, r6(l['height']), 0])
        T.node('size', 'sizeOverLife', size=[r6(t['width'])] * 2, curve=keys([(0, [1]), (1, [0])]))
        c = linear(t['colour'])
        T.node('colour', 'colourOverLife', gradient=keys([(0, c + [t['opacity']]), (1, [0, 0, 0, t['opacity']])]))
        T.node('draw', 'ribbon', texture='asset.effects.fx.mask-line', tiling=1)
        T.extra['travel'] = self.travel_of(l)
        return T

    def ribbon(self, effect, l, persistent, ride):
        r = l['ribbon']
        L = Layer(l['id'], {**l, 'offset': None} if ride else l)
        life = sec(max(r['durationTicks'], 1))
        L.node('spawn', 'spawner', mode='stream', rate=50, duration=0 if (persistent or not ride) else r6(sec(max(ride['durationTicks'], 1))),
               life=[r6(life), r6(life)])
        L.node('at', 'shape', shape='point', offset=self.ride_offset(l, ride))
        if r.get('widthOverLife'):
            L.node('size', 'sizeOverLife', size=[r6(r['width'])] * 2,
                   curve=keys([(k['at'], [k['value']]) for k in r['widthOverLife']]))
        else:
            L.node('size', 'sizeOverLife', size=[r6(r['width'])] * 2)
        ts = {0.0, 1.0} | {k['at'] for k in (r.get('colourOverLife') or []) + (r.get('opacityOverLife') or [])}
        intensity = l.get('intensity', 1.0)
        grad = []
        for t in sorted(ts):
            if r.get('colourOverLife'):
                c = sample_colour_keys(r['colourOverLife'], t)
            else:
                a0, b0 = linear(l['colour']), linear(l['accent'])
                c = [a0[i] + (b0[i] - a0[i]) * t for i in range(3)]
            a = sample_keys(r['opacityOverLife'], t) if r.get('opacityOverLife') else 1.0 - t
            grad.append((t, c + [a * intensity]))
        L.node('colour', 'colourOverLife', gradient=keys(grad))
        if not persistent:
            # The old strip faded in and out over its layer's life as a whole, held at
            # its end until its last points are gone (a period long enough not to repeat).
            dur = sec(max(l['durationTicks'], 1))
            period = sec(max(effect['durationTicks'], 1)) if effect.get('loop') else dur + life
            L.drive('fade', 'curveOverTime', 'colour', 'opacity', clock='effect', period=r6(period),
                    curve=keys([(t, [envelope(min(t * period / dur, 1.0))]) for t in times(period, [dur])]))
        if r.get('additiveOverLife'):
            L.node('shading', 'shading', additive=keys([(k['at'], [k['value']]) for k in r['additiveOverLife']]))
        tiling = dict(tile=r6(r['tile']), scroll=r6(r['scroll']) if r.get('scroll') else None) if r.get('tile') else dict(tiling=1)
        L.node('draw', 'ribbon', texture=self.texture(l, 'mask-line'),
               blend='alpha' if l.get('blend') == 'normal' else 'additive', **tiling)
        if ride:
            L.extra['travel'] = ride['travel']
        elif l.get('follow'):
            L.extra['space'] = 'world'
        return [L]

    def beam(self, effect, l, persistent):
        """A zigzag redrawn 15 times a second; a textured beam is lightning, redrawn 20
        times a second on broad bends with a finer crackle, its texture repeating every
        six widths, a normal-blended one partly covering, with `forks` thinner branches
        (a layer each)."""
        textured = bool(l.get('texture'))
        spread = l.get('spread', 0.15)
        out = []
        for fork in range(1 + (l.get('forks') or 0 if textured else 0)):
            L = Layer(l['id'] + ('-fork%d' % fork if fork else ''), {**l, 'name': None} if fork else l)
            L.node('spawn', 'spawner', **{**self.life(effect, l, persistent), 'count': 7 if fork else 13})
            bolt = dict(hops=20, bends=r6(spread), jitter=r6(spread * 0.35)) if textured else dict(hops=15, jitter=r6(spread))
            L.node('line', 'beam', fromOffset=[0, r6(l['height']), 0], toOffset=[0, r6(l['height']), 0],
                   fork=fork or None, **bolt)
            self.size_and_opacity(L, l, persistent, l['size'] * (0.55 if fork else 1.0), lambda t: 1.0)
            if textured and l.get('blend') == 'normal':
                # The old bolt covered partly, so its colour held on bright ground.
                L.node('shading', 'shading', additive=keys([(0, [0.6]), (1, [0.6])]))
            tiling = dict(tile=r6(max(l['size'] * 6.0, 0.5))) if textured else dict(tiling=1)
            L.node('draw', 'ribbon', texture=self.texture(l, 'mask-line'),
                   blend='alpha' if l.get('blend') == 'normal' else 'additive', **tiling)
            out.append(L)
        return out

    def pillar(self, effect, l, persistent):
        L = Layer(l['id'], l)
        L.node('spawn', 'spawner', **self.life(effect, l, persistent))
        L.node('at', 'shape', shape='point', offset=[0, r6(l['height'] * 0.5), 0])
        grow = (lambda t: 1.0) if persistent or l.get('scaleOverLife') else (lambda t: 1.0 - t * 0.5)
        self.size_and_opacity(L, l, persistent, l['size'] * 2.0, grow)
        # An open cone, three tenths as wide at its top.
        self.billboard(L, l, self.texture(l, 'mask-pillar'), False, 0.4, facing='column',
                       axis=[0, r6(max(l['height'], 0.1)), 0], taper=0.3)
        return [L]

    def burst(self, effect, l, persistent):
        L = Layer(l['id'], l)
        dur = sec(max(l['durationTicks'], 1))
        spread = l.get('spread', 1.0)
        disc = l.get('distribution') == 'disc'
        L.node('spawn', 'spawner', mode='burst', count=l['count'], life=[r6(dur), r6(dur)])
        L.node('at', 'shape', shape='disc' if disc else 'point', radius=r6(spread) if disc else None,
               offset=[0, 0.15 if disc else 1.2, 0])
        L.node('out', 'launch', direction='cap', angle=180, inner=150,
               speed=[r6(spread * 0.45 / dur), r6(spread * 1.12 / dur)])
        size = l['size'] * (1.0 if l.get('texture') else 2.0)
        L.node('size', 'sizeOverLife', size=[r6(size)] * 2, curve=keys([(0, [1]), (1, [0.35])]))
        c = linear(l['colour'])
        a = l.get('intensity', 1.0)
        L.node('colour', 'colourOverLife', gradient=keys([(t, c + [envelope(t) * a]) for t in times(dur)]))
        self.note(effect, l, 'sparks thrown out with random speeds, not on a golden spiral')
        self.billboard(L, l, self.texture(l, 'mask-disc'), False, 0.4)
        return [L]

    def streaks(self, effect, l, persistent):
        L = Layer(l['id'], l)
        dur = sec(max(l['durationTicks'], 1))
        spread = l.get('spread', 1.0)
        life = dur / 1.4
        rate = l['count'] / life
        L.node('spawn', 'spawner', mode='stream', rate=r6(rate), duration=0 if persistent else r6(dur),
               life=[r6(life), r6(life)])
        L.node('at', 'shape', shape='ring', radius=r6(spread * 0.7), offset=[0, 0.25, 0])
        L.node('rise', 'launch', direction='up', speed=[r6(l['height'] / life)] * 2)
        length = l.get('length', 1.0)
        L.node('size', 'sizeOverLife', size=[r6(l['size'])] * 2)
        c = linear(l['colour'])
        a = l.get('intensity', 1.0)
        L.node('colour', 'colourOverLife', gradient=keys([(t, c + [math.sin(t * math.pi) * a]) for t in times(life)]))
        self.note(effect, l, 'rising columns approximated by a stream')
        self.billboard(L, l, self.texture(l, 'mask-disc'), False, 0.4, facing='axis', axis=[0, r6(length), 0])
        return [L]

    def fall_ticks(self, l):
        """Ticks a rain layer's drops fall."""
        return max(1, round(max(l['durationTicks'], 1) / max(l.get('fallSpeed', 1.0), 0.05)))

    def rain(self, effect, l, persistent):
        """Drops falling onto a disc, each launching up to the delay late; where each lands,
        a flash on the ground and splash fragments thrown up and out. A rain of a model is
        the model falling onto the target."""
        fall = sec(self.fall_ticks(l))
        if l.get('model'):
            return [self.model_rain(effect, l)]
        delay = max(l.get('launchDelayMs', 0.0), 0.0) / 1000.0
        spread = l.get('spread', 1.0)
        count = l['count']
        out = []
        L = Layer(l['id'], l)
        if delay > 0:
            L.node('spawn', 'spawner', mode='stream', rate=r6(count / delay), duration=r6(delay), life=[r6(fall)] * 2)
        else:
            L.node('spawn', 'spawner', mode='burst', count=count, life=[r6(fall)] * 2)
        L.node('at', 'shape', shape='disc', radius=r6(spread), offset=[0, r6(l['height']), 0])
        L.node('fall', 'launch', direction='axis', axis=[0, -1, 0], speed=[r6(l['height'] / fall)] * 2)
        c = linear(l['colour'])
        a = l.get('intensity', 1.0)
        # Shards `length` times as long as wide, each 0.8–1.15 of the size.
        L.node('size', 'sizeOverLife', size=[r6(l['size'] * 0.8), r6(l['size'] * 1.15)])
        L.node('colour', 'colourOverLife', gradient=keys([(0, c + [a]), (1, c + [a])]))
        i = l.get('impact')
        if i:
            L.node('landed', 'emit', when='death')
            if i['count'] > 1:
                L.node('splashed', 'emit', when='death', count=[i['count']] * 2)
        self.flipbook(L, l)
        self.billboard(L, l, self.texture(l, 'mask-disc'), False, 0.4, facing='velocity',
                       aspect=r6(l.get('length', 0.9)))
        out.append(L)
        if not i:
            return out
        idur = sec(max(i['durationTicks'], 1))
        ci, ca = linear(i['colour']), linear(i['accent'])
        # A flash on the ground where each drop lands.
        F = Layer(l['id'] + '-flash', {**l, 'name': None})
        F.node('spawn', 'spawner', mode='event', layer=l['id'], event='landed', life=[r6(idur)] * 2)
        F.node('at', 'shape', shape='point', offset=[0, 0.05, 0])
        F.node('size', 'sizeOverLife', size=[r6(i['spread'] * 2.0)] * 2, curve=keys([(0, [0.35]), (1, [1.35])]))
        F.node('colour', 'colourOverLife', gradient=keys([(t, ci + [(1 - t) ** 3 * 0.9 * a]) for t in times(idur)]))
        F.node('draw', 'billboard', texture='asset.effects.fx.mask-glow', facing='ground', soft=0)
        out.append(F)
        # Fragments thrown out on an arc `height` high, `spread` far.
        S = Layer(l['id'] + '-splash', {**l, 'name': None})
        S.node('spawn', 'spawner', mode='event', layer=l['id'], event='splashed' if i['count'] > 1 else 'landed',
               life=[r6(idur)] * 2)
        S.node('at', 'shape', shape='point', offset=[0, 0.08, 0])
        reach, rise = i['spread'], 4.0 * i['height']
        tilt = 2.0 * (90.0 - math.degrees(math.atan2(rise, reach)))
        far = math.hypot(reach, rise) / idur
        S.node('out', 'launch', direction='cap', angle=r6(tilt), inner=r6(tilt), speed=[r6(far * 0.55), r6(far)])
        if i['height'] > 0:
            S.node('arc', 'physics', gravity=[0, r6(-8.0 * i['height'] * 0.775 / (idur * idur)), 0])
        S.node('size', 'sizeOverLife', size=[r6(i['size'])] * 2, curve=keys([(0, [1.0]), (1, [0.4])]))
        S.node('colour', 'colourOverLife', gradient=keys([(t, [ci[k] + (ca[k] - ci[k]) * t for k in range(3)] + [(1 - t) ** 1.5 * a]) for t in times(idur)]))
        S.node('spin', 'spin', angle=[0, 360], speed=[r6(math.degrees(3.0 / idur))] * 2)
        S.node('draw', 'billboard', texture=self.texture(l, 'mask-disc'), soft=0.4, aspect=1.5)
        out.append(S)
        return out

    def model_rain(self, effect, l):
        """The model falling from the layer's height onto the target, turned as authored."""
        if l['count'] > 1:
            self.note(effect, l, 'model rain falls as one model at the centre')
        m = l['model']
        L = Layer(l['id'], l)
        fall = sec(self.fall_ticks(l))
        L.node('spawn', 'spawner', mode='burst', count=1, life=[r6(fall)] * 2)
        L.node('at', 'shape', shape='point', offset=[0, 0.02, 0], follow='emitter')
        L.node('size', 'sizeOverLife', size=[r6(l['size'])] * 2)
        c = linear(l['colour'])
        a = min(l.get('intensity', 1.0), 1.0)
        L.node('colour', 'colourOverLife', gradient=keys([(0, c + [a]), (1, c + [a])]))
        rot = m.get('rotation') or {'x': 0, 'y': 0, 'z': 0}
        L.node('model', 'mesh', model=m['asset'], index=m.get('index', 1) if m.get('index', 1) != 1 else None,
               rotation=[r6(rot['x']), r6(rot['y']), r6(rot['z'])])
        L.extra['travel'] = self.rain_travel(l)
        return L

    def rain_travel(self, l):
        return {'durationTicks': self.fall_ticks(l), 'dropHeight': l['height']}

    # Effects ----------------------------------------------------------------------------

    def layer(self, effect, l, by_id, package, path):
        persistent = l.get('sustain', False) or effect['id'] in self.status_only
        shape = l['shape']
        ride = None
        if l.get('rides'):
            ridden = by_id.get(l['rides'])
            if ridden is None or not ridden.get('enabled', True):
                self.note(effect, l, 'rides a missing layer')
            elif ridden['shape'] == 'rain':
                if not ridden.get('model'):
                    self.note(effect, l, 'rides rain: emits where the first drop falls')
                ride = {'travel': self.rain_travel(ridden), 'height': 0.0,
                        'durationTicks': self.fall_ticks(ridden), 'offset': l.get('offset')}
            else:
                ride = {'travel': self.travel_of(ridden), 'height': ridden['height'],
                        'durationTicks': ridden['durationTicks'], 'offset': l.get('offset')}
                if ridden.get('startTick', 0) != l.get('startTick', 0):
                    self.note(effect, l, 'starts apart from the layer it rides')
        if shape in ('billboard', 'glow', 'ring'):
            return self.quad(effect, l, persistent)
        if shape == 'particles':
            return self.particles(effect, l, persistent, ride)
        if shape == 'light':
            return self.light(effect, l, persistent)
        if shape == 'sound':
            return self.sound(effect, l, persistent, package, path)
        if shape == 'mesh':
            return self.mesh(effect, l, persistent)
        if shape in ('missile', 'wavefront'):
            return self.missile(effect, l, persistent)
        if shape == 'ribbon':
            return self.ribbon(effect, l, persistent, ride)
        if shape == 'beam':
            return self.beam(effect, l, persistent)
        if shape == 'pillar':
            return self.pillar(effect, l, persistent)
        if shape == 'burst':
            return self.burst(effect, l, persistent)
        if shape == 'streaks':
            return self.streaks(effect, l, persistent)
        if shape == 'rain':
            return self.rain(effect, l, persistent)
        raise ValueError(shape)

    def effect(self, effect, package, path):
        self.current = effect
        old = [l for l in effect.get('layers', [])]
        by_id = {l['id']: l for l in old}
        persistent_effect = effect['id'] in self.status_only
        layers = []
        for l in old:
            if not l.get('enabled', True):
                continue
            for L in self.layer(effect, l, by_id, package, path):
                layers.append((draw_order(L), len(layers),
                               L.placement(effect.get('loop'), l.get('sustain', False) or persistent_effect)))
        # Layers draw in their order; the old player drew every sprite that adds light,
        # then those that cover, then its cones, then its strips.
        layers = [placed for _, _, placed in sorted(layers, key=lambda x: x[:2])]
        out = {k: v for k, v in effect.items() if k not in ('layers', 'graphs')}
        out['layers'] = layers + effect.get('graphs', [])
        return out


def converted(effect):
    """`effect` (an old-format dict: `layers` of old shapes and `graphs`) as layers of graphs
    alone; for the effect generators whose helpers still write old light layers."""
    conv = Converter(set())
    out = conv.effect(effect, None, None)
    if conv.sounds:
        raise ValueError('sound layers need a package: convert their files instead')
    return out


def main():
    args = sys.argv[1:]
    status = set()
    if '--status' in args:
        i = args.index('--status')
        status = set(json.load(open(args[i + 1]))['status'])
        del args[i:i + 2]
    conv = Converter(status)
    converted = 0
    def write(path, value):
        # The editor's file format (serde_json, ryu): small numbers down to 1e-5 in
        # decimals, smaller ones as `1.5e-6`.
        def number(m):
            mantissa, exponent = m.group(1), int(m.group(2))
            if exponent <= 5:
                return format(decimal.Decimal(m.group(0)), 'f')
            return '%se-%d' % (mantissa, exponent)

        text = json.dumps(value, indent=2, ensure_ascii=False)
        text = re.sub(r'(?<=[\s\[:])(-?\d+(?:\.\d+)?)e-(\d+)(?=[\s,\]])', number, text)
        with open(path, 'w') as f:
            f.write(text + '\n')

    for package in args:
        root = os.path.join(package, 'effects')
        for dirpath, _, files in os.walk(root):
            for name in sorted(files):
                if not name.endswith('.json'):
                    continue
                path = os.path.join(dirpath, name)
                effect = json.load(open(path))
                if not effect.get('layers') or all('graph' in l for l in effect['layers']):
                    continue
                out = conv.effect(effect, package, path)
                write(path, out)
                converted += 1
    for package, rel, event in conv.sounds:
        p = os.path.join(package, 'sounds', rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        write(p, event)
    print('converted %d effects, %d sound events' % (converted, len(conv.sounds)))
    for n in conv.notes:
        print('  ' + n)


if __name__ == '__main__':
    main()
