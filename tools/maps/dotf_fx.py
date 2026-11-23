"""Effect building blocks for Defense of the Forest's forest heroes (D113/D115 authoring
nodes): each function returns one graph layer (a chain from its Spawner to its renderer) or
one legacy layer (lights, sounds, meshes, missiles and the ribbons riding them).

Units are metres, seconds and degrees; sizes full widths. Colours are linear RGB lists;
gradients are built from them by `hot`, `soft`, `late` and `hold`. Textures are the base
package's `asset.effects.fx.*` and `asset.effects.vfx.*`.

Used by tools/maps/dotf_spells_4.py (and free for the other hero scripts)."""

FX = 'asset.effects.fx.'
VFX = 'asset.effects.vfx.'

# Palettes (linear RGB, values above 1 glow).
FROST = [0.35, 0.75, 1.6]
ICE = [0.6, 0.9, 1.35]
VIOLET = [0.62, 0.36, 1.45]
DEEP_VIOLET = [0.42, 0.14, 1.0]
MAGENTA = [1.15, 0.3, 1.05]
GOLD = [1.4, 1.02, 0.42]
BONE = [1.25, 1.15, 0.95]
FIRE = [1.6, 0.55, 0.15]
STEEL = [1.1, 1.15, 1.25]
SAND = [0.62, 0.5, 0.34]
DUST = [0.72, 0.62, 0.48]
STONE = [0.24, 0.22, 0.2]
SLIME = [0.78, 0.7, 0.92]
DARK = [0.08, 0.03, 0.1]
CREAM = [1.3, 1.15, 0.9]
RUST = [1.2, 0.42, 0.2]


def mul(c, k):
    return [round(x * k, 3) for x in c]


def whiten(c, k=0.5):
    return [round(x + (1.6 - x) * k, 3) for x in c]


def keys(*pairs):
    return {'keys': [{'t': t, 'v': v if isinstance(v, list) else [v]} for t, v in pairs]}


def hot(c, peak=0.08, mid=0.4, tail=0.2):
    """A flash's or spark's colour: a hot core of the colour at the peak, the colour, then a dim tail."""
    return [(0, [0, 0, 0, 0]), (peak, whiten(c, 0.25) + [1]), (mid, c + [0.85]), (1, mul(c, tail) + [0])]


def soft(c, peak=0.25, a=1.0):
    """A soft rise to the colour and a long fade."""
    return [(0, c + [0]), (peak, c + [a]), (1, mul(c, 0.4) + [0])]


def late(c, peak=0.75):
    """Gathering: the colour peaks late in life."""
    return [(0, [0, 0, 0, 0]), (peak, whiten(c, 0.3) + [1]), (1, mul(c, 0.3) + [0])]


def hold(c, a=1.0, fin=0.12, fout=0.82):
    """Fades in, holds, fades out (decals, auras, loops)."""
    return [(0, c + [0]), (fin, c + [a]), (fout, c + [a]), (1, c + [0])]


def chain(nodes):
    """A layer's graph: `nodes` are (kind, settings) in flow order, wired out → in."""
    out, wires = [], []
    for i, node in enumerate(nodes):
        kind, settings = node[0], node[1]
        nid = node[2] if len(node) > 2 else '%s%d' % (kind, i)
        out.append({'id': nid, 'kind': kind, 'at': [0.0, i * 150.0], 'inputs': settings})
        if i:
            wires.append({'from': '%s.out' % out[i - 1]['id'], 'to': '%s.in' % nid})
    return {'nodes': out, 'wires': wires}


def layer(id, name, *nodes, start=0, follow=None, anchor=None):
    d = {'id': id, 'name': name, 'graph': chain(nodes)}
    if start:
        d['startTick'] = start
    if follow is not None:
        d['follow'] = follow
    if anchor:
        d['anchor'] = anchor
    return d


def burst(count, life, time=0.0, ends=None, fade=0.0):
    s = {'mode': 'burst', 'count': count, 'time': time, 'life': list(life)}
    return ('spawner', s)


def stream(rate, life, duration=0.0, delay=0.0, curve=None, ends=None, fade=0.0):
    s = {'mode': 'stream', 'rate': rate, 'duration': duration, 'delay': delay, 'life': list(life)}
    if curve:
        s['rateCurve'] = keys(*curve)
    return ('spawner', s)


def on(layer_id, event, life, spray=0.0, rate=0.0, curve=None):
    s = {'mode': 'event', 'layer': layer_id, 'event': event, 'life': list(life)}
    if spray:
        s.update(spray=spray, rate=rate)
    if curve:
        s['rateCurve'] = keys(*curve)
    return ('spawner', s)


def shape(kind='point', y=0.0, radius=1.0, inner=0.0, height=0.0, fill='volume', follow='none', offset=None, size=None):
    s = {'shape': kind, 'offset': offset or [0.0, y, 0.0]}
    if kind != 'point':
        s.update(radius=radius, inner=inner, height=height, fill=fill)
    if size:
        s['size'] = size
    if follow != 'none':
        s['follow'] = follow
    return ('shape', s)


def launch(direction='outward', speed=(2, 4), angle=30.0, axis=None, inherit=0.0):
    s = {'direction': direction, 'speed': list(speed), 'angle': angle}
    if axis:
        s['axis'] = axis
    if inherit:
        s['inherit'] = inherit
    return ('launch', s)


def physics(gravity=0.0, drag=0.0, wind=None):
    s = {'gravity': [0.0, gravity, 0.0], 'drag': drag}
    if wind:
        s['wind'] = wind
    return ('physics', s)


def turbulence(strength=3.0, scale=1.5, speed=1.0):
    return ('turbulence', {'strength': strength, 'scale': scale, 'speed': speed})


def orbit(lo, hi):
    return ('orbit', {'speed': [lo, hi]})


def path(frm='caster', to='target', fy=2.0, ty=2.0, arc=0.0, progress=None):
    s = {'from': frm, 'fromOffset': [0.0, fy, 0.0], 'to': to, 'toOffset': [0.0, ty, 0.0], 'arc': arc}
    if progress:
        s['progress'] = keys(*progress)
    return ('path', s)


def beam(amplitude=0.0, waves=1.0, speed=1.0, jitter=0.0, fy=None, ty=None):
    """Along the caster–target line; `fy`, `ty` raise its ends from the feet (caster, target)."""
    s = {}
    if fy is not None:
        s['fromOffset'] = [0.0, fy, 0.0]
    if ty is not None:
        s['toOffset'] = [0.0, ty, 0.0]
    s.update(amplitude=amplitude, waves=waves, speed=speed, jitter=jitter)
    return ('beam', s)


def bounce(restitution=0.3, friction=0.5, die=False):
    return ('bounce', {'restitution': restitution, 'friction': friction, 'onHit': 'die' if die else 'bounce'})


def size(curve, lo=1.0, hi=None, stretch=0.0):
    s = {'size': [lo, lo if hi is None else hi], 'curve': keys(*curve)}
    if stretch:
        s['stretch'] = stretch
    return ('sizeOverLife', s)


def colour(gradient, lo=1.0, hi=None, shift=(0.0, 0.0, 0.0), hue=0.0, team=False):
    s = {'gradient': keys(*gradient), 'brightness': [lo, lo if hi is None else hi], 'shift': list(shift)}
    if hue:
        s['hue'] = hue
    if team:
        s['team'] = 'on'
    return ('colourOverLife', s)


def spin(lo=0.0, hi=360.0, slo=0.0, shi=0.0):
    return ('spin', {'angle': [lo, hi], 'speed': [slo, shi]})


def flip(columns=8, rows=8, first=0, last=63, play='life', fps=30.0, start='first'):
    return ('flipbook', {'columns': columns, 'rows': rows, 'first': first, 'last': last, 'play': play,
                         'fps': fps, 'start': start})


def emit(when, count=(1, 1), interval=0.1, chance=1.0, id='hit'):
    return ('emit', {'when': when, 'count': list(count), 'interval': interval, 'chance': chance}, id)


def board(texture, blend='additive', facing='camera', soft=0.0, axis=None):
    s = {'texture': texture if texture.startswith('asset.') else FX + texture, 'blend': blend, 'facing': facing}
    if soft:
        s['soft'] = soft
    if axis:
        s['axis'] = axis
    return ('billboard', s)


def ribbon(texture, blend='additive', tiling=1.0):
    return ('ribbon', {'texture': texture if texture.startswith('asset.') else FX + texture, 'blend': blend,
                       'tiling': tiling})


POP = [(0, 0.3), (0.12, 1.0), (1, 0.7)]
GROW = [(0, 0.15), (0.5, 0.85), (1, 1.0)]
SHRINK = [(0, 1.0), (1, 0.0)]
SPARK = [(0, 0.3), (0.06, 1.0), (1, 0.0)]
BUMP = [(0, 0.0), (0.2, 1.0), (1, 0.0)]
TWINKLE = [(0, 0.0), (0.2, 1.0), (0.45, 0.4), (0.7, 1.0), (1, 0.0)]
FLAT = [(0, 1.0), (1, 1.0)]
INHALE = [(0, 1.15), (0.2, 1.0), (1, 1.04)]


K = 1.8  # small particles read at the game camera only from about a metre up


# --- Roles ---------------------------------------------------------------------------

def flash(id, c, sz, y=1.5, life=0.3, tex='burst-flash', shift=1.2, bright=1.0, start=0):
    return layer(id, 'Flash', burst(1, (life, life)), shape('point', y), size(POP, sz),
                 colour(hot(c), bright, shift=(0, 0.45, shift)), spin(), board(tex), start=start)


def glow(id, c, sz, life=0.8, y=0.35, bright=0.7, start=0, count=1):
    return layer(id, 'Ground glow', burst(count, (life, life)), shape('point', y), size(GROW, sz * 0.7, sz),
                 colour(soft(c, 0.2), bright), board('soft-disc', facing='ground', soft=0.5), start=start)


def orb(id, c, sz, y=2.0, life=0.8, bright=1.0, shift=0.5, start=0, follow=None):
    """A soft glow in the air (camera facing)."""
    return layer(id, 'Orb glow', burst(1, (life, life)), shape('point', y), size(POP, sz),
                 colour(soft(c, 0.15), bright, shift=(0, 0.4, shift)), board('soft-dot-wide'), start=start,
                 follow=follow)


def ring(id, c, r0, r1, life=0.45, y=0.45, tex='ring-clean', shift=1.0, bright=1.0, count=1, rate=0.0,
         dur=0.0, start=0, curve=None):
    spawner = stream(rate, (life, life), dur) if rate else burst(count, (life, life))
    return layer(id, 'Shock ring', spawner, shape('point', y),
                 size(curve or [(0, r0 / max(r1, 0.01)), (0.5, 0.88), (1, 1.0)], r1 * 2),
                 colour(hot(c, 0.1, 0.45), bright, shift=(0, 0.45, shift)), spin(),
                 board(tex, facing='ground', soft=0.5), start=start)


def implode(id, c, r0, r1, life=0.6, y=0.5, tex='ring-thick', shift=2.0, rate=0.0, dur=0.0, start=0):
    """A ring shrinking with late alpha: gathering, anticipation."""
    spawner = stream(rate, (life, life), dur) if rate else burst(1, (life, life))
    return layer(id, 'Gathering ring', spawner, shape('point', y), size([(0, 1.0), (1, r1 / r0)], r0 * 2),
                 colour(late(c), 1.0, shift=(0, 0.2, shift)), spin(), board(tex, facing='ground', soft=0.5),
                 start=start)


def decal(id, tex, sz, life, c, a=1.0, y=0.12, blend='additive', spin_speed=0.0, shift=(0, 0, 0), start=0,
          sustain=False, fin=0.08, fout=0.7):
    if sustain:
        life *= 1.3
    spawner = burst(1, (life, life))
    return layer(id, 'Ground mark', spawner, shape('point', y),
                 size([(0, 0.85), (fin * 2, 1.0), (1, 1.03)], sz),
                 colour(hold(c, a, fin, fout), 1.0, shift=shift), spin(0, 360, spin_speed, spin_speed),
                 board(tex, blend=blend, facing='ground', soft=0.3), start=start)


def shade(id, sz, life, a=0.45, start=0, sustain=False):
    """A dark alpha pool under a spell: contrast for what glows above it."""
    return decal(id, VFX + 'mote', sz, life, [0.02, 0.01, 0.03], a, y=0.08, blend='alpha', start=start,
                 sustain=sustain)


def sparks(id, c, n, speed=(8, 14), life=(0.3, 0.7), y=1.2, radius=0.4, gravity=-12.0, drag=2.0, sz=0.7,
           stretch=0.07, kind='sphere', direction='outward', angle=30.0, bright=(1.0, 3.0), shift=1.5,
           start=0, tex='pin-dot', inner=0.0, height=0.0):
    return layer(id, 'Sparks', burst(n, life), shape(kind, y, radius, inner, height, fill='surface'),
                 launch(direction, speed, angle), physics(gravity, drag), size(SPARK, sz * K, stretch=stretch),
                 colour(hot(c, 0.06), bright[0], bright[1], shift=(0, 0.45, shift)),
                 board(tex, facing='velocity'), start=start)


def motes(id, c, rate, life=(0.8, 1.6), dur=0.0, kind='cylinder', y=0.5, radius=2.0, height=1.0, inner=0.0,
          speed=(0.5, 2.0), gravity=2.0, drag=0.8, sz=(0.45, 1.1), spin_orbit=None, bright=(1.0, 3.0),
          shift=1.0, tex='star-glint', burst_n=0, start=0, ends=None, follow='none', twinkle=True,
          direction='up'):
    spawner = burst(burst_n, life) if burst_n else stream(rate, life, dur, ends=ends, fade=0.5 if ends else 0.0)
    nodes = [spawner, shape(kind, y, radius, inner, height, follow=follow), launch(direction, speed, 25),
             physics(gravity, drag)]
    if spin_orbit:
        nodes.append(orbit(*spin_orbit))
    nodes += [size(TWINKLE if twinkle else BUMP, sz[0] * K, sz[1] * K),
              colour(soft(c, 0.2), bright[0], bright[1], shift=(0, 0.4, shift)), spin(), board(tex)]
    return layer(id, 'Motes', *nodes, start=start)


def column(id, c, rate, dur, radius=0.8, speed=(10, 18), life=(0.35, 0.6), width=(0.8, 1.6), gravity=12.0,
           stretch=0.25, shift=0.8, bright=(0.8, 1.6), y=0.2, tex='soft-beam', start=0, inner=0.0):
    """Rays shooting up: from the ground to the sky."""
    return layer(id, 'Column', stream(rate, life, dur), shape('cylinder', y, radius, inner, 0.3),
                 launch('up', speed), physics(gravity, 0.3), size([(0, 0.4), (0.25, 1.0), (1, 0.3)], width[0],
                                                                  width[1], stretch=stretch),
                 colour(hot(c, 0.15, 0.5), bright[0], bright[1], shift=(0, 0.45, shift)),
                 board(tex, facing='velocity'), start=start)


def smoke(id, c, a, rate, dur, life=(1.0, 1.8), radius=1.5, y=0.8, sz=(2.0, 5.0), rise=(0.5, 1.5),
          drag=0.6, start=0, kind='cylinder', height=0.5, inner=0.0, speed_dir='up', burst_n=0, tex='fire-smoke',
          first=14):
    spawner = burst(burst_n, life) if burst_n else stream(rate, life, dur)
    return layer(id, 'Smoke', spawner, shape(kind, y, radius, inner, height), launch(speed_dir, rise, 40),
                 physics(0.3, drag), turbulence(1.0, 2.0, 0.6), size([(0, sz[0] / sz[1]), (1, 1.0)], sz[1]),
                 spin(0, 360, -30, 30), flip(first=first, last=63),
                 colour([(0, c + [0]), (0.18, c + [a]), (1, mul(c, 0.7) + [0])]),
                 board(tex, blend='alpha', soft=1.0), start=start)


def dust(id, c, a, n, radius=2.0, speed=(6, 12), life=(0.6, 1.2), sz=(1.5, 4.5), y=0.3, start=0, drag=2.5):
    """A ring of dust thrown outward over the ground (alpha)."""
    return layer(id, 'Dust', burst(n, life), shape('ring', y, radius, 0.6, 0.3), launch('outward', speed),
                 physics(1.0, drag), size([(0, sz[0] / sz[1]), (1, 1.0)], sz[1]), spin(0, 360, -40, 40),
                 flip(first=10, last=63), colour([(0, c + [0]), (0.15, c + [a]), (1, mul(c, 0.8) + [0])]),
                 board('fire-smoke', blend='alpha', soft=1.0), start=start)


def debris(id, c, n, radius=1.0, speed=(6, 12), life=(0.8, 1.4), sz=(0.35, 0.8), y=0.6, gravity=-30.0,
           angle=55.0, start=0, tex='chunk'):
    """Lumps thrown up that fall and settle (alpha)."""
    return layer(id, 'Debris', burst(n, life), shape('sphere', y, radius), launch('cone', speed, angle),
                 physics(gravity, 0.3), bounce(0.3, 0.6), size([(0, 1.0), (0.85, 1.0), (1, 0.0)], sz[0] * K, sz[1] * K),
                 spin(0, 360, -600, 600), flip(2, 2, 0, 3, 'random'),
                 colour([(0, c + [1]), (0.85, c + [1]), (1, c + [0])], 0.8, 1.2),
                 board(VFX + tex, blend='alpha', soft=0.2), start=start)


def shards(id, c, n, radius=1.5, speed=(6, 11), life=(0.5, 1.0), sz=1.2, y=0.5, angle=35.0, gravity=-18.0,
           start=0, tex='cross-glint', stretch=0.08, bright=(1.0, 2.5), shift=1.0):
    """Bright splinters thrown up and out (ice, quills, bone)."""
    return layer(id, 'Shards', burst(n, life), shape('cylinder', y, radius, 0.2, 0.4), launch('cone', speed, angle),
                 physics(gravity, 1.2), size([(0, 0.4), (0.08, 1.0), (1, 0.2)], sz * 0.6 * K, sz * K, stretch=stretch),
                 colour(hot(c, 0.07, 0.4, 0.3), bright[0], bright[1], shift=(0, 0.45, shift)),
                 board(tex, facing='velocity'), start=start)


def spiral(id, c, rate, dur, radius=2.0, height=0.4, speed=(2, 5), orbit_speed=(160, 300), life=(0.6, 1.1),
           sz=(0.5, 1.3), gravity=6.0, start=0, inner=0.5, y=0.3, tex='star-glint', shift=1.0, bright=(1.0, 2.5)):
    """Glints spiralling up around the anchor."""
    return layer(id, 'Spiral', stream(rate, life, dur), shape('cylinder', y, radius, inner, height),
                 launch('up', speed), physics(gravity, 0.6), orbit(*orbit_speed), size(TWINKLE, sz[0] * K, sz[1] * K),
                 colour(soft(c, 0.2), bright[0], bright[1], shift=(0, 0.2, shift)), spin(), board(tex), start=start)


def swirl(id, c, sz, life, speed=120.0, y=0.4, a=0.9, tex='swirl', start=0, sustain=False, shift=0.5):
    if sustain:
        life *= 1.3
    spawner = burst(1, (life, life))
    return layer(id, 'Swirl', spawner, shape('point', y), size([(0, 0.2), (0.15, 1.0), (0.85, 1.0), (1, 0.6)], sz),
                 colour(hold(c, a, 0.1, 0.8), 1.0, shift=(0, 0.2, shift)), spin(0, 360, speed, speed),
                 board(tex, facing='ground', soft=0.4), start=start)


def halo(id, c, rate, life=0.6, y=2.0, sz=(1.6, 3.2), shift=1.0, bright=0.8, ends=None, tex='ring-wispy'):
    """Rings pulsing around a body at chest height (a buff's loop)."""
    return layer(id, 'Halo', stream(rate, (life, life), 0.0, ends=ends, fade=0.4), shape('point', y),
                 size([(0, sz[0] / sz[1]), (1, 1.0)], sz[1]), colour(soft(c, 0.3, 1.0), bright * 1.6, shift=(0, 0.4, shift)),
                 spin(), board(tex, facing='ground', soft=0.4))


def stun_stars(id, y=5.2):
    """Glints circling over a stunned head."""
    return layer(id, 'Stun stars', stream(12, (0.8, 1.0), 0.0),
                 shape('ring', y, 1.5, 0.9, 0.0), orbit(260, 320), size([(0, 0.0), (0.2, 1.0), (0.8, 1.0), (1, 0.0)], 2.8),
                 colour(soft(GOLD, 0.2), 2.4, shift=(0, 0.4, 1.0)), spin(0, 360, 200, 200), board('star-glint'))


# --- Legacy layers ---------------------------------------------------------------------

def light(id, colour_hex, reach, height, intensity, ticks, start=0, sustain=False):
    d = {'id': id, 'shape': 'light', 'colour': colour_hex, 'accent': colour_hex, 'durationTicks': ticks, 'count': 1,
         'size': reach, 'height': height, 'intensity': intensity}
    if start:
        d['startTick'] = start
    if sustain:
        d['sustain'] = True
    return d


def sound(id, asset, volume=0.6, pitch=1.0, ticks=40, start=0, loop=False):
    d = {'id': id, 'shape': 'sound', 'colour': '#ffffff', 'accent': '#ffffff', 'durationTicks': ticks, 'count': 1,
         'size': 0.5, 'height': 0, 'sound': {'asset': asset, 'role': 'audio', 'index': 1, 'volume': volume,
                                             'pitch': pitch, 'loop': loop, 'fadeInTicks': 0, 'fadeOutTicks': 8,
                                             'referenceDistance': 8, 'maxDistance': 60}}
    if start:
        d['startTick'] = start
    if loop:
        d['sustain'] = True
    return d


def missile(id, colour_hex, accent, sz, ticks, arc=0.0, height=2.0, intensity=2.0, tex=VFX + 'mote'):
    """A head travelling from the event's origin to its point over `ticks`."""
    return {'id': id, 'shape': 'missile', 'colour': colour_hex, 'accent': accent, 'durationTicks': ticks, 'count': 1,
            'size': sz, 'height': height, 'arcHeight': arc, 'blend': 'additive', 'intensity': intensity, 'core': 0.85,
            'texture': {'asset': tex, 'role': 'image', 'index': 1}}


def tail(id, rides, colour_hex, width, ticks, life=10, tex=VFX + 'wake', intensity=1.3):
    """A ribbon riding a missile layer."""
    return {'id': id, 'shape': 'ribbon', 'colour': colour_hex, 'accent': colour_hex, 'durationTicks': ticks,
            'count': 1, 'size': width, 'height': 0, 'rides': rides, 'blend': 'additive', 'intensity': intensity,
            'texture': {'asset': tex, 'role': 'image', 'index': 1},
            'ribbon': {'durationTicks': life, 'width': width, 'tile': 1.5, 'scroll': 3.0,
                       'opacityOverLife': [{'at': 0, 'value': 1.0}, {'at': 1, 'value': 0.0}],
                       'additiveOverLife': [{'at': 0, 'value': 0.8}, {'at': 1, 'value': 0.6}]}}


def trail_motes(id, rides, colour_hex, accent, ticks, rate=60, sz=0.25, life=14, intensity=2.5):
    """Sparkles left behind a missile (world space)."""
    return {'id': id, 'shape': 'particles', 'colour': colour_hex, 'accent': accent, 'durationTicks': ticks,
            'count': 32, 'size': sz, 'height': 0, 'rides': rides, 'blend': 'additive', 'intensity': intensity,
            'texture': {'asset': VFX + 'mote', 'role': 'image', 'index': 1},
            'emitter': {'mode': 'continuous', 'lifetimeTicks': life, 'rate': rate, 'speed': 0.8, 'speedVariation': 0.6,
                        'direction': {'x': 0, 'y': 1, 'z': 0}, 'coneDegrees': 180, 'gravity': -1.0, 'drag': 1.0,
                        'spawnRadius': 0.15, 'startSize': sz, 'endSize': 0.02, 'spin': 0, 'fadeIn': 0.0,
                        'fadeOut': 0.6, 'space': 'world'}}


def mesh(id, model, ticks, socket=None, sz=1.0, rotation=(0, 0, 0), offset=None, sustain=True):
    d = {'id': id, 'shape': 'mesh', 'colour': '#ffffff', 'accent': '#ffffff', 'durationTicks': ticks, 'count': 1,
         'size': sz, 'height': 0, 'blend': 'normal', 'sustain': sustain, 'follow': True,
         'model': {'asset': model, 'role': 'geometry', 'index': 1,
                   'rotation': {'x': rotation[0], 'y': rotation[1], 'z': rotation[2]}}}
    if socket:
        d['attachment'] = {'socket': socket, 'fallback': 'origin', 'inheritRotation': True}
    if offset:
        d['offset'] = {'x': offset[0], 'y': offset[1], 'z': offset[2]}
    return d


def effect(id, name, description, ticks, graphs, layers=(), loop=False):
    return {'id': id, 'name': name, 'description': description, 'durationTicks': ticks, 'loop': loop,
            'layers': list(layers), 'graphs': list(graphs)}


def delayed(effect, ticks):
    """The effect with every layer starting `ticks` later (a landing timed by the spell)."""
    for g in effect['graphs'] + effect['layers']:
        g['startTick'] = g.get('startTick', 0) + ticks
    effect['durationTicks'] += ticks
    return effect
