"""Writes the Enchanted Forest's looping environment effects (D113 graphs) and the glowing
scenery that plays them (D194): fireflies over flower beds, spores rising from glowing
mushrooms, cold spirit flames in old braziers, mist wisps over still water. Colours are the
forest's: cyan, teal and pale blue light, never green magic, never gold.

    python3 tools/effects/enchanted_forest.py

Rewrites base/effects/environment/*.json and base/scenery/ancient/glow-*.json."""
import copy, json, os

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
EFFECTS = os.path.join(ROOT, 'base', 'effects', 'environment')
SCENERY = os.path.join(ROOT, 'base', 'scenery', 'ancient')
FX = 'asset.effects.fx.'


def curve(*keys):
    return {'keys': [{'t': t, 'v': list(v) if isinstance(v, (list, tuple)) else [v]} for t, v in keys]}


def layer(id, name, nodes):
    """One graph: the nodes in a chain, wired in order, laid out down a column."""
    out, wires = [], []
    for i, (kind, inputs) in enumerate(nodes):
        out.append({'id': f'{kind}{i}', 'kind': kind, 'at': [0.0, 150.0 * i], 'inputs': inputs})
        if i:
            wires.append({'from': f'{out[i - 1]["id"]}.out', 'to': f'{out[i]["id"]}.in'})
    return {'id': id, 'name': name, 'graph': {'nodes': out, 'wires': wires}}


TWINKLE = curve((0, 0.0), (0.12, 1.0), (0.3, 0.45), (0.48, 1.0), (0.66, 0.5), (0.84, 1.0), (1, 0.0))


def effect(id, name, description, graphs, ticks=240):
    return {'id': f'effect.environment.{id}', 'name': name, 'description': description,
            'durationTicks': ticks, 'loop': True, 'layers': graphs}


def fireflies():
    flies = layer('flies', 'Fireflies', [
        ('spawner', {'mode': 'stream', 'rate': 9, 'duration': 0.0, 'delay': 0.0, 'life': [4.0, 7.5]}),
        ('shape', {'shape': 'cylinder', 'radius': 9.0, 'height': 3.0, 'offset': [0, 0.6, 0]}),
        ('launch', {'direction': 'up', 'speed': [0.05, 0.3]}),
        ('physics', {'gravity': [0, 0.02, 0], 'drag': 0.8}),
        ('turbulence', {'strength': 1.6, 'scale': 4.0, 'speed': 0.35}),
        ('sizeOverLife', {'size': [0.5, 0.85], 'curve': TWINKLE}),
        ('colourOverLife', {'gradient': curve((0, (0, 0, 0, 0)), (0.1, (0.55, 1.35, 1.1, 1)),
                                              (0.85, (0.35, 1.1, 1.2, 1)), (1, (0.05, 0.3, 0.4, 0))),
                            'brightness': [3.0, 8.0], 'shift': [0, 0.25, 1.6]}),
        ('billboard', {'texture': FX + 'pin-dot'}),
    ])
    glow = layer('glow', 'Glow', [
        ('spawner', {'mode': 'stream', 'rate': 3.5, 'duration': 0.0, 'delay': 0.0, 'life': [3.0, 6.0]}),
        ('shape', {'shape': 'cylinder', 'radius': 8.0, 'height': 2.6, 'offset': [0, 0.8, 0]}),
        ('physics', {'drag': 0.8}),
        ('turbulence', {'strength': 1.2, 'scale': 4.0, 'speed': 0.3}),
        ('sizeOverLife', {'size': [1.5, 2.4], 'curve': TWINKLE}),
        ('colourOverLife', {'gradient': curve((0, (0, 0, 0, 0)), (0.15, (0.4, 1.2, 1.1, 1)),
                                              (1, (0.05, 0.25, 0.35, 0))),
                            'brightness': [0.7, 1.4], 'shift': [0, 0.2, 0.9]}),
        ('billboard', {'texture': FX + 'soft-dot-tight'}),
    ])
    return effect('fireflies', 'Fireflies', 'Cold fireflies drifting low over the flowers.', [flies, glow], 300)


def spores():
    rising = layer('spores', 'Spores', [
        ('spawner', {'mode': 'stream', 'rate': 6.0, 'duration': 0.0, 'delay': 0.0, 'life': [3.0, 5.0]}),
        ('shape', {'shape': 'disc', 'radius': 2.4, 'offset': [0, 0.6, 0]}),
        ('launch', {'direction': 'up', 'speed': [0.25, 0.6]}),
        ('physics', {'gravity': [0, 0.12, 0], 'drag': 0.4}),
        ('turbulence', {'strength': 0.7, 'scale': 2.5, 'speed': 0.4}),
        ('sizeOverLife', {'size': [0.28, 0.5], 'curve': TWINKLE}),
        ('colourOverLife', {'gradient': curve((0, (0, 0, 0, 0)), (0.15, (0.45, 1.15, 1.7, 1)),
                                              (0.7, (0.25, 0.75, 1.4, 0.8)), (1, (0.05, 0.15, 0.45, 0))),
                            'brightness': [1.5, 4.5], 'shift': [0, 0.2, 1.4]}),
        ('billboard', {'texture': FX + 'pin-dot'}),
    ])
    pool = layer('pool', 'Ground glow', [
        ('spawner', {'mode': 'stream', 'rate': 0.7, 'duration': 0.0, 'delay': 0.0, 'life': [2.5, 3.5]}),
        ('shape', {'shape': 'point', 'offset': [0, 0.12, 0]}),
        ('sizeOverLife', {'size': [3.0, 3.8], 'curve': curve((0, 0.85), (0.5, 1.0), (1, 0.85))}),
        ('colourOverLife', {'gradient': curve((0, (0, 0, 0, 0)), (0.3, (0.3, 0.8, 1.2, 1)),
                                              (0.7, (0.3, 0.8, 1.2, 1)), (1, (0, 0, 0, 0))),
                            'brightness': [0.18, 0.28], 'shift': [0, 0.1, 0.3]}),
        ('billboard', {'texture': FX + 'soft-dot-wide', 'facing': 'ground', 'soft': 0.3}),
    ])
    return effect('glow-spores', 'Glow spores', 'Pale spores rising from glowing mushrooms.', [rising, pool])


def wisps():
    mist = layer('mist', 'Mist', [
        ('spawner', {'mode': 'stream', 'rate': 0.7, 'duration': 0.0, 'delay': 0.0, 'life': [7.0, 11.0]}),
        ('shape', {'shape': 'cylinder', 'radius': 18.0, 'height': 0.6, 'offset': [0, 0.5, 0]}),
        ('physics', {'drag': 0.5}),
        ('turbulence', {'strength': 0.6, 'scale': 9.0, 'speed': 0.15}),
        ('sizeOverLife', {'size': [6.0, 10.0], 'curve': curve((0, 0.6), (0.5, 1.0), (1, 1.3))}),
        ('colourOverLife', {'gradient': curve((0, (0.7, 0.92, 1.0, 0)), (0.35, (0.7, 0.92, 1.0, 0.16)),
                                              (0.7, (0.7, 0.92, 1.0, 0.12)), (1, (0.7, 0.92, 1.0, 0))),
                            'brightness': [0.9, 1.1], 'shift': [0, 0, 0]}),
        ('spin', {'angle': [0, 360], 'speed': [-6, 6]}),
        ('billboard', {'texture': FX + 'soft-dot-wide', 'blend': 'alpha', 'soft': 1.0}),
    ])
    motes = layer('motes', 'Water motes', [
        ('spawner', {'mode': 'stream', 'rate': 3.0, 'duration': 0.0, 'delay': 0.0, 'life': [3.0, 6.0]}),
        ('shape', {'shape': 'cylinder', 'radius': 16.0, 'height': 1.5, 'offset': [0, 0.6, 0]}),
        ('physics', {'gravity': [0, 0.05, 0], 'drag': 0.7}),
        ('turbulence', {'strength': 0.9, 'scale': 5.0, 'speed': 0.3}),
        ('sizeOverLife', {'size': [0.18, 0.34], 'curve': TWINKLE}),
        ('colourOverLife', {'gradient': curve((0, (0, 0, 0, 0)), (0.1, (0.7, 1.2, 1.8, 1)),
                                              (1, (0.1, 0.25, 0.6, 0))),
                            'brightness': [1.5, 4.0], 'shift': [0, 0.2, 1.2]}),
        ('billboard', {'texture': FX + 'pin-dot'}),
    ])
    return effect('lake-wisps', 'Lake wisps', 'Mist and pale motes over still water.', [mist, motes], 400)


def glints():
    """Moonlight on still water: quick star glints on the surface over a faint cyan glow
    under it, as if the shallows lit themselves."""
    flash = curve((0, 0.0), (0.15, 1.0), (0.4, 0.3), (1, 0.0))
    stars = layer('glints', 'Glints', [
        ('spawner', {'mode': 'stream', 'rate': 10.0, 'duration': 0.0, 'delay': 0.0, 'life': [0.5, 1.4]}),
        ('shape', {'shape': 'cylinder', 'radius': 9.0, 'height': 0.05, 'offset': [0, 0.08, 0]}),
        ('sizeOverLife', {'size': [0.35, 0.9], 'curve': flash}),
        ('colourOverLife', {'gradient': curve((0, (0, 0, 0, 0)), (0.15, (0.75, 1.2, 1.6, 1)),
                                              (1, (0.1, 0.3, 0.5, 0))),
                            'brightness': [2.0, 6.0], 'shift': [0, 0.15, 1.4]}),
        ('spin', {'angle': [0, 360], 'speed': [-20, 20]}),
        ('billboard', {'texture': FX + 'star-glint'}),
    ])
    glow = layer('glow', 'Water glow', [
        ('spawner', {'mode': 'stream', 'rate': 0.6, 'duration': 0.0, 'delay': 0.0, 'life': [4.0, 6.0]}),
        ('shape', {'shape': 'disc', 'radius': 3.0, 'offset': [0, 0.05, 0]}),
        ('sizeOverLife', {'size': [12.0, 18.0], 'curve': curve((0, 0.8), (0.5, 1.0), (1, 0.85))}),
        ('colourOverLife', {'gradient': curve((0, (0, 0, 0, 0)), (0.35, (0.2, 0.85, 1.0, 1)),
                                              (0.7, (0.2, 0.85, 1.0, 1)), (1, (0, 0, 0, 0))),
                            'brightness': [0.12, 0.2], 'shift': [0, 0.1, 0.2]}),
        ('billboard', {'texture': FX + 'soft-dot-wide', 'facing': 'ground', 'soft': 0.3}),
    ])
    return effect('water-glints', 'Water glints', 'Moonlit glints and a faint glow on still water.', [stars, glow], 320)


def spirit_flame():
    """A cold flame: a white-cyan heart, wisps licking up, sparks, a pale halo."""
    heart = layer('heart', 'Heart', [
        ('spawner', {'mode': 'stream', 'rate': 7, 'duration': 0.0, 'delay': 0.0, 'life': [0.5, 0.9]}),
        ('shape', {'shape': 'disc', 'radius': 0.25, 'offset': [0, 0.2, 0]}),
        ('launch', {'direction': 'up', 'speed': [0.8, 1.4]}),
        ('physics', {'drag': 0.6}),
        ('sizeOverLife', {'size': [0.9, 1.4], 'curve': curve((0, 0.6), (0.25, 1.0), (1, 0.3))}),
        ('colourOverLife', {'gradient': curve((0, (0, 0, 0, 0)), (0.2, (0.85, 1.25, 1.7, 1)),
                                              (0.7, (0.35, 0.85, 1.5, 0.8)), (1, (0.05, 0.2, 0.5, 0))),
                            'brightness': [1.8, 2.8], 'shift': [0, 0.15, 1.0]}),
        ('billboard', {'texture': FX + 'soft-dot-tight'}),
    ])
    tongues = layer('tongues', 'Tongues', [
        ('spawner', {'mode': 'stream', 'rate': 16, 'duration': 0.0, 'delay': 0.0, 'life': [0.4, 0.8]}),
        ('shape', {'shape': 'disc', 'radius': 0.35, 'offset': [0, 0.25, 0]}),
        ('launch', {'direction': 'up', 'speed': [1.8, 3.2]}),
        ('physics', {'gravity': [0, 0.8, 0], 'drag': 0.8}),
        ('turbulence', {'strength': 1.4, 'scale': 1.2, 'speed': 1.4}),
        ('sizeOverLife', {'size': [0.45, 0.8], 'curve': curve((0, 0.4), (0.3, 1.0), (1, 0.2)), 'stretch': 0.5}),
        ('colourOverLife', {'gradient': curve((0, (0, 0, 0, 0)), (0.15, (0.6, 1.15, 1.7, 1)),
                                              (0.6, (0.2, 0.7, 1.4, 0.8)), (1, (0.03, 0.12, 0.4, 0))),
                            'brightness': [1.4, 2.6], 'shift': [0, 0.2, 1.2]}),
        ('billboard', {'texture': FX + 'soft-beam-thin', 'facing': 'velocity'}),
    ])
    sparks = layer('sparks', 'Sparks', [
        ('spawner', {'mode': 'stream', 'rate': 6, 'duration': 0.0, 'delay': 0.0, 'life': [0.9, 1.8]}),
        ('shape', {'shape': 'disc', 'radius': 0.4, 'offset': [0, 0.4, 0]}),
        ('launch', {'direction': 'up', 'speed': [1.5, 3.0]}),
        ('physics', {'gravity': [0, 0.3, 0], 'drag': 0.9}),
        ('turbulence', {'strength': 1.6, 'scale': 1.5, 'speed': 1.0}),
        ('sizeOverLife', {'size': [0.1, 0.2], 'curve': TWINKLE}),
        ('colourOverLife', {'gradient': curve((0, (0, 0, 0, 0)), (0.1, (0.8, 1.3, 1.9, 1)),
                                              (1, (0.1, 0.3, 0.7, 0))),
                            'brightness': [2.0, 5.0], 'shift': [0, 0.2, 1.4]}),
        ('billboard', {'texture': FX + 'pin-dot'}),
    ])
    halo = layer('halo', 'Halo', [
        ('spawner', {'mode': 'stream', 'rate': 1.2, 'duration': 0.0, 'delay': 0.0, 'life': [1.8, 2.4]}),
        ('shape', {'shape': 'point', 'offset': [0, 0.6, 0]}),
        ('sizeOverLife', {'size': [3.4, 4.2], 'curve': curve((0, 0.9), (0.5, 1.0), (1, 0.9))}),
        ('colourOverLife', {'gradient': curve((0, (0, 0, 0, 0)), (0.3, (0.35, 0.8, 1.3, 1)),
                                              (0.7, (0.35, 0.8, 1.3, 1)), (1, (0, 0, 0, 0))),
                            'brightness': [0.22, 0.32], 'shift': [0, 0.1, 0.3]}),
        ('billboard', {'texture': FX + 'soft-dot-wide'}),
    ])
    return effect('spirit-flame', 'Spirit flame', 'A cold blue flame burning in an old brazier.',
                  [heart, tongues, sparks, halo], 120)


def scenery():
    """Glowing pieces: (id, name, model, light, effects)."""
    cyan, teal, pale = '#5fd8ff', '#46e0c8', '#a8e4ff'
    return [
        ('glow-mushrooms', 'Glowing mushrooms', 'mushrooms-01-01',
         {'x': 0, 'y': 0.25, 'z': 0, 'color': cyan, 'intensity': 2.4, 'range': 1.3, 'falloff': 'linear',
          'flicker': {'amount': 0.15, 'rate': 0.6}},
         [{'effect': 'effect.environment.glow-spores', 'y': 0.1}]),
        ('glow-mushrooms-tall', 'Glowing mushrooms, tall', 'mushrooms-02-01',
         {'x': 0, 'y': 0.4, 'z': 0, 'color': cyan, 'intensity': 2.4, 'range': 1.2, 'falloff': 'linear',
          'flicker': {'amount': 0.15, 'rate': 0.5}},
         [{'effect': 'effect.environment.glow-spores', 'y': 0.2}]),
        ('glow-flowers', 'Firefly flowers', 'flower-06-01',
         {'x': 0, 'y': 0.6, 'z': 0, 'color': teal, 'intensity': 0.9, 'range': 2.4, 'falloff': 'linear'},
         [{'effect': 'effect.environment.fireflies', 'y': 0.0}]),
        ('spirit-brazier', 'Spirit brazier', 'brazier-02',
         {'x': 0, 'y': 1.3, 'z': 0, 'color': pale, 'intensity': 2.6, 'range': 6.0, 'falloff': 'linear',
          'flicker': {'amount': 0.25, 'rate': 7.0}},
         [{'effect': 'effect.environment.spirit-flame', 'y': 0.95}]),
        ('glow-lily-pads', 'Glowing lily pads', 'lily-pad-d',
         None,
         [{'effect': 'effect.environment.water-glints', 'y': 0.0}]),
        ('lake-wisps', 'Lake wisps', 'flower-07-03',
         None,
         [{'effect': 'effect.environment.lake-wisps', 'y': 0.0}]),
    ]


if __name__ == '__main__':
    os.makedirs(EFFECTS, exist_ok=True)
    for e in (fireflies(), spores(), wisps(), glints(), spirit_flame()):
        name = e['id'].split('.')[-1]
        with open(os.path.join(EFFECTS, name + '.json'), 'w') as f:
            f.write(json.dumps(e, indent=2) + '\n')
        print('effect', e['id'])
    for id, name, model, light, effects in scenery():
        d = {'id': f'scenery.ancient.{id}', 'name': name, 'category': 'foliage', 'type': 'prop',
             'model': f'asset.models.ancient.{model}'}
        if light:
            d['light'] = light
        d['effects'] = effects
        with open(os.path.join(SCENERY, id + '.json'), 'w') as f:
            f.write(json.dumps(d, indent=2) + '\n')
        print('scenery', d['id'])
