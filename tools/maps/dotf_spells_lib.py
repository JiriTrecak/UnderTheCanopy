"""Ability helpers for Defense of the Forest's forest heroes (abilities/heroes/<key>/): the
fixed literals, targeting, casts, statuses and effect bindings, and where files go. Numbers
are Dota 2's: distances at 70 Dota units a cell, time at 40 ticks a second."""
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
PACKAGE = os.path.join(ROOT, 'base', 'maps', 'skirmish', 'defense-of-the-forest.utcm')
KITS = os.path.join(ROOT, 'tools', 'maps', 'dotf_heroes')
R = 70.0   # Dota units a cell
T = 40     # ticks a second
REVALIDATE = ['caster', 'target', 'range', 'visibility', 'relationship']


def cells(units):
    return round(units / R, 1)


def ticks(seconds):
    return round(seconds * T)


def write(path, doc):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'w') as f:
        json.dump(doc, f, indent=2, ensure_ascii=False)
        f.write('\n')


# Abilities ------------------------------------------------------------------------------
def rp(name):
    return {'rankParameter': name}


def ranks_of(params):
    n = len(next(iter(params.values())))
    return [{k: v[i] for k, v in params.items()} for i in range(n)]


def whole(v):
    """Ranges and radii of aims and queries are whole world units."""
    return int(round(v)) if isinstance(v, float) else v


def targeting(kind, relations, rng=0, radius=None, allow_self=None, filter_=None, visible=True):
    rng, radius = whole(rng), whole(radius)
    t = {'kind': kind, 'alive': True, 'visible': visible, 'relations': relations,
         'allowSelf': kind == 'self' if allow_self is None else allow_self, 'range': rng, 'outOfRange': 'reject'}
    if radius is not None:
        t['radius'] = radius
    if filter_:
        t['filter'] = filter_
    return t


def cast(prepare=0, recover=0, mana=0, cooldown=0, channel=None):
    c = {'prepareTicks': prepare, 'recoverTicks': recover}
    if channel:
        c['channel'] = channel
    c.update({'cost': {'resource': 'mana', 'amount': mana, 'commit': 'release'},
              'cooldown': {'ticks': cooldown, 'start': 'release', 'scope': 'ability'},
              'cancelBeforeRelease': 'refund', 'revalidateAtRelease': REVALIDATE})
    return c


def anims(prepare, release=None, recover=None, channel=None, fallback='cast'):
    a = {'prepare': prepare, 'release': release or prepare, 'recover': recover or release or prepare,
         'fallback': fallback}
    if channel:
        a['channel'] = channel
    return a


def bind(id, effect, event, anchor='target', status=None, lasting=False, delivery=False, radius=False):
    b = {'id': id, 'effect': effect, 'event': event, 'anchor': anchor}
    if status:
        b['statusId'] = status
    if lasting:
        b['lifetime'] = 'status'
    if delivery:
        b['durationFrom'] = 'delivery'
    if radius:
        b['sizeFrom'] = 'radius'
    return b


def status(id, amount, target='target', polarity='negative', dispel=True, **more):
    s = {'op': 'status', 'target': target, 'id': id, 'amount': amount, 'polarity': polarity, 'dispel': dispel}
    s.update(more)
    return s


def damage(amount, target='target', kind='spell', **more):
    d = {'op': 'damage', 'target': target, 'amount': amount, 'damageType': kind}
    d.update(more)
    return d


def query(radius, relations=('enemy',), center='caster', **more):
    q = {'center': center, 'radius': whole(radius), 'relations': list(relations)}
    q.update(more)
    return q


def enemy_is():
    return {'kind': 'relation', 'of': 'target', 'to': 'caster', 'is': 'enemy'}


def passive_shell():
    return {'activation': 'passive', 'targeting': targeting('self', ['ally']), 'cast': cast(), 'onRelease': []}


def ability_id(hero, key):
    return f'ability.lanes.{hero}.{key}'


def effect_id(hero, name):
    return f'effect.lanes.{hero}.{name}'


def icon_id(hero, key):
    return f'asset.icons.defense-of-the-forest.{hero}-{key}'


def finish(hero, key, doc):
    """An ability document: its id, icon and order of fields."""
    out = {'id': ability_id(hero, key)}
    out.update(doc)
    if os.path.isdir(os.path.join(PACKAGE, 'assets', 'icons', f'{hero}-{key}')):
        out['presentation'] = dict({'icon': icon_id(hero, key)}, **out['presentation'])
    return out


def main(makers):
    only = set(sys.argv[1:])
    for key, make in makers.items():
        if only and key not in only:
            continue
        abilities, effects, text, kit, extra = make()
        for akey, doc in abilities.items():
            write(os.path.join(PACKAGE, 'abilities', 'heroes', key, akey + '.json'), finish(key, akey, doc))
        for e in effects:
            write(os.path.join(PACKAGE, 'effects', 'heroes', key, e['id'].split('.')[-1] + '.json'), e)
        for path, doc in extra.items():
            write(os.path.join(PACKAGE, path), doc)
        write(os.path.join(PACKAGE, 'text', 'en', f'hero-{key}.json'), dict(sorted(text.items())))
        write(os.path.join(KITS, key + '.json'), kit)
        print(key, len(abilities), 'abilities', len(effects), 'effects',
              sum(len(e.get('graphs', [])) for e in effects), 'layers')

