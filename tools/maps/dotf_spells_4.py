"""Six forest heroes of Defense of the Forest (2026-11-22): Hexbeetle, Frostweaver, Quillback,
Dunelord, Pebblehide and Mourncap: their abilities (numbers from the MOBA heroes they play like,
Dota 2 7.x: distances at 70 Dota units a cell, time at 40 ticks a second), the effects of every
visible moment (authoring nodes, tools/maps/dotf_fx.py), their words, kits
(tools/maps/dotf_heroes/<key>.json), the units they summon or wield, and the ability icon
spec (tools/icons/specs/dotf-abilities-4.json).

    python3 tools/maps/dotf_spells_4.py

Then the content step (tools/maps/defense_of_the_forest.py `content()`) writes the heroes."""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import dotf_fx as F  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(HERE))
PACKAGE = os.path.join(ROOT, 'base', 'maps', 'skirmish', 'defense-of-the-forest.utcm')
R = 70.0
T = 40


def cells(units):
    return max(1, round(units / R))


def ticks(seconds):
    return round(seconds * T)


REVALIDATE = ['caster', 'target', 'range', 'visibility', 'relationship']
OUT = {}      # package path → document
TEXT = {}     # hero key → {text key: words}
ICONS = []    # icon spec items


def rp(name):
    return {'rankParameter': name}


def ranks(**params):
    """Rank objects from parameter lists (one value per rank)."""
    n = len(next(iter(params.values())))
    return [{k: v[i] for k, v in params.items()} for i in range(n)]


def spell(key, name, kind, relations, range_, ops, *, params, prepare=0, recover=8, mana=None, cooldown=None,
          allow_self=False, radius=None, visible=True, animations=None, effects=(), extra=None):
    """A targeted ability; `mana` and `cooldown` (seconds) ranked lists or numbers."""
    p = dict(params)
    cost = 0
    if isinstance(mana, list):
        p['mana'] = mana
        cost = rp('mana')
    elif mana:
        cost = mana
    cd = 0
    if isinstance(cooldown, list):
        p['cooldown'] = [ticks(c) for c in cooldown]
        cd = rp('cooldown')
    elif cooldown:
        cd = ticks(cooldown)
    if isinstance(range_, list):
        p['range'] = range_
        range_ = rp('range')
    targeting = {'kind': kind, 'relations': relations, 'allowSelf': allow_self, 'alive': True, 'visible': visible,
                 'range': range_, 'outOfRange': 'reject'}
    if radius is not None:
        targeting['radius'] = radius
    d = {'id': name, 'activation': 'targeted', 'ranks': ranks(**p), 'targeting': targeting,
         'cast': {'prepareTicks': prepare, 'recoverTicks': recover,
                  'cost': {'resource': 'mana', 'amount': cost, 'commit': 'release'},
                  'cooldown': {'ticks': cd, 'start': 'release', 'scope': 'ability'},
                  'cancelBeforeRelease': 'refund', 'revalidateAtRelease': REVALIDATE},
         'onRelease': ops}
    d.update(extra or {})
    d['presentation'] = presentation(key, name, animations, effects)
    return d


def passive(key, name, *, params, ops=(), animations=None, effects=(), extra=None):
    d = {'id': name, 'activation': 'passive', 'ranks': ranks(**params),
         'targeting': {'kind': 'self', 'relations': ['ally'], 'allowSelf': True, 'alive': True, 'visible': True,
                       'range': 0, 'outOfRange': 'reject'},
         'cast': {'prepareTicks': 0, 'recoverTicks': 0, 'cost': {'resource': 'mana', 'amount': 0, 'commit': 'release'},
                  'cooldown': {'ticks': 0, 'start': 'release', 'scope': 'ability'},
                  'cancelBeforeRelease': 'refund', 'revalidateAtRelease': REVALIDATE},
         'onRelease': list(ops)}
    d.update(extra or {})
    d['presentation'] = presentation(key, name, animations, effects)
    return d


def presentation(key, name, animations, effects):
    short = name.split('.')[-1]
    a = animations or ('cast', 'cast', 'idle')
    anim = {'prepare': a[0], 'release': a[1], 'recover': a[2], 'fallback': 'cast'}
    if len(a) > 3:
        anim['channel'] = a[3]
    return {'icon': f'asset.icons.defense-of-the-forest.{key}-{short}', 'animations': anim,
            'effects': [b for b in effects]}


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


def status(id, amount, target='target', polarity='negative', dispel=True, query=None, **fields):
    d = {'op': 'status', 'id': id, 'target': target, 'amount': amount, 'polarity': polarity, 'dispel': dispel}
    if query:
        d['query'] = query
    d.update(fields)
    return d


def damage(amount, target='target', query=None, kind='spell', **fields):
    d = {'op': 'damage', 'target': target, 'amount': amount, 'damageType': kind}
    if query:
        d['query'] = query
    d.update(fields)
    return d


def around(center, radius, relations=('enemy',), allow_self=False, max_targets=32, **more):
    d = {'center': center, 'radius': radius, 'relations': list(relations), 'allowSelf': allow_self,
         'maxTargets': max_targets}
    d.update(more)
    return d


def write_ability(key, doc):
    OUT[f'abilities/heroes/{key}/{doc["id"].split(".")[-1]}.json'] = doc


def write_effect(key, doc):
    OUT[f'effects/heroes/{key}/{doc["id"].split(".")[-1]}.json'] = doc


def fx_id(key, name):
    return f'effect.lanes.{key}.{name}'


def icon(key, ability, kind, title, subject):
    ICONS.append({'name': f'dotf-{key}-{ability}', 'kind': kind, 'faction': 'neutral',
                  'dir': f'base/maps/skirmish/defense-of-the-forest.utcm/assets/icons/{key}-{ability}',
                  'id': f'asset.icons.defense-of-the-forest.{key}-{ability}', 'title': title,
                  'tags': ['icon', 'ability', 'defense-of-the-forest'], 'subject': subject})


# Shared looks, per hero (each hero owns its effects).
def stunned(key):
    e = F.effect(fx_id(key, 'stunned'), 'Stunned', 'Glints circling a stunned head.', 40,
                 [F.stun_stars('stars')], loop=True)
    write_effect(key, e)
    return e['id']


def slowed(key, c, name='chilled', desc='A slowed unit trailing cold motes.'):
    e = F.effect(fx_id(key, name), name.capitalize(), desc, 80, [
        F.motes('motes', c, 14, life=(0.8, 1.3), radius=1.4, height=3.0, y=0.4, speed=(0.2, 0.8), gravity=-0.5,
                sz=(0.35, 0.7), tex='star-glint', shift=1.0, bright=(1.2, 2.5)),
        F.halo('ring', c, 1.5, life=1.4, y=0.35, sz=(2.6, 3.6), bright=0.7)], loop=True)
    write_effect(key, e)
    return e['id']


# =======================================================================================
# Hexbeetle (Witch Doctor)
# =======================================================================================

def hexbeetle():
    k = 'hexbeetle'
    a = 'ability.lanes.hexbeetle.'
    stun = stunned(k)

    # --- Bouncing Gourd: a gourd that bounces between enemies, stunning each ---------------
    write_effect(k, F.effect(fx_id(k, 'gourd-hop'), 'Gourd hop',
        'A bone gourd arcing in from the last victim, cracking on the next in a violet puff.', 30, [
        F.flash('flash', F.BONE, 3.5, y=2.6, life=0.25, start=6),
        F.orb('glow', F.VIOLET, 4.0, y=2.4, life=0.5, bright=0.8, start=6),
        F.ring('ring', F.VIOLET, 0.5, 2.4, life=0.35, y=0.5, start=6),
        F.sparks('sparks', F.VIOLET, 22, speed=(6, 11), life=(0.25, 0.55), y=2.4, start=6),
        F.shards('bone', F.BONE, 8, radius=0.3, speed=(5, 9), life=(0.4, 0.8), sz=0.6, y=2.4, start=6,
                 tex='pin-dot'),
        F.smoke('puff', [0.35, 0.22, 0.5], 0.5, 0, 0, burst_n=5, life=(0.5, 0.9), radius=0.6, y=2.2,
                sz=(1.0, 2.6), start=6)],
        layers=[F.missile('gourd', '#e9dcc2', '#ffffff', 0.9, 7, arc=1.4, height=2.4, intensity=2.2),
                F.missile('gourd-glow', '#8a5cff', '#c9b8ff', 2.0, 7, arc=1.4, height=2.4, intensity=0.9),
                F.tail('trail', 'gourd', '#a98bff', 0.5, 7, life=8),
                F.trail_motes('motes', 'gourd', '#c9b8ff', '#8a5cff', 7, rate=50),
                F.light('light', '#8a5cff', 6, 2.0, 4.0, 10, start=6),
                F.sound('crack', 'asset.audio.combat.blunt-2', 0.5, 1.3, 20, start=6)]))
    write_effect(k, F.effect(fx_id(k, 'gourd-throw'), 'Gourd throw', 'A violet spark at the throwing hand.', 16, [
        F.orb('glow', F.VIOLET, 2.5, y=3.0, life=0.3, bright=0.9),
        F.sparks('sparks', F.VIOLET, 10, speed=(3, 6), life=(0.2, 0.4), y=3.0, gravity=-4)]))
    write_ability(k, spell(k, a + 'bouncing-gourd', 'unit', ['enemy'], cells(700), [
        {'op': 'branch', 'condition': {'kind': 'matches', 'of': 'target', 'filter': {'heroes': True}},
         'then': [damage(rp('heroDamage'))], 'else': [damage(rp('creepDamage'))]},
        status('stun', rp('creepStun'), heroDuration=rp('heroStun'), stun=True)],
        params=dict(heroDamage=[75, 80, 85, 90], creepDamage=[50, 100, 150, 200], creepStun=[ticks(5)] * 4,
                    heroStun=[ticks(1)] * 4, bounces=[3, 5, 7, 9]),
        prepare=14, recover=12, mana=[110, 120, 130, 140], cooldown=[20, 18, 16, 14],
        animations=('throw', 'throw', 'throw'),
        extra={'delivery': {'kind': 'chain', 'bounces': rp('bounces'), 'radius': cells(575), 'intervalTicks': 14,
                            'retentionPermille': 1000, 'repeatTargets': True}},
        effects=[bind('throw', fx_id(k, 'gourd-throw'), 'released', 'caster'),
                 bind('hop', fx_id(k, 'gourd-hop'), 'impact'),
                 bind('stun', stun, 'statusApplied', status='stun', lasting=True)]))

    # --- Mending Chant: toggled heal around him, mana every second --------------------------
    write_effect(k, F.effect(fx_id(k, 'chant-aura'), 'Mending chant',
        'A slow golden ring breathing round the chanter, notes of light rising off it.', 80, [
        F.decal('rune', 'bloom-sigil', 15.0, 2.0, F.mul(F.GOLD, 0.8), 0.9, spin_speed=12, sustain=True, shift=(0, 0.3, 0.4)),
        F.halo('pulse', F.GOLD, 0.9, life=2.2, y=0.4, sz=(9.0, 14.5), bright=0.55, ends='effect'),
        F.motes('notes', F.GOLD, 14, life=(1.2, 2.0), radius=6.0, inner=0.3, height=0.5, y=0.3, speed=(1.5, 3.0),
                gravity=1.5, sz=(0.4, 1.1), ends='effect', bright=(1.0, 3.0)),
        F.spiral('spiral', F.whiten(F.GOLD, 0.2), 10, 0, radius=1.6, life=(0.8, 1.2), sz=(0.4, 0.9),
                 y=0.5, height=2.0)], layers=[F.light('light', '#ffcf6a', 10, 2.0, 2.5, 80, sustain=True)],
        loop=True))
    write_effect(k, F.effect(fx_id(k, 'chant-heal'), 'Chant mend', 'A small golden lift on a mended ally.', 30, [
        F.orb('glow', F.GOLD, 2.6, y=2.2, life=0.5, bright=0.5),
        F.motes('glints', F.GOLD, 0, burst_n=8, life=(0.5, 0.9), radius=0.9, height=2.0, y=0.6, speed=(2, 4),
                gravity=3, sz=(0.5, 0.9))]))
    write_ability(k, spell(k, a + 'mending-chant', 'self', ['ally'], 0, [
        status('chanting', 40, 'caster', 'positive', False, lifetime='instance'),
        {'op': 'heal', 'target': 'target', 'query': around('caster', cells(500), ['ally'], True),
         'amount': rp('heal')}],
        params=dict(heal=[8, 12, 16, 20], upkeep=[4, 6, 8, 10]), allow_self=True,
        recover=10, mana=[35, 40, 45, 50], cooldown=1, animations=('chant', 'chant', 'chant'),
        extra={'persistent': {'durationTicks': 144000, 'intervalTicks': 20, 'anchor': 'caster',
                              'endsWithCaster': True, 'upkeepMana': rp('upkeep'), 'toggle': True}},
        effects=[bind('aura', fx_id(k, 'chant-aura'), 'statusApplied', status='chanting', lasting=True),
                 bind('mend', fx_id(k, 'chant-heal'), 'healed')]))

    # --- Curse Mark: marks enemies; they take more the more they took since -----------------
    write_effect(k, F.effect(fx_id(k, 'curse-cast'), 'Curse cast',
        'A violet sigil stamped on the ground, dark motes spat up from it.', 50, [
        F.shade('under', 8.0, 1.2, 0.5),
        F.decal('sigil', 'bloom-sigil', 7.0, 1.1, F.VIOLET, 1.0, spin_speed=-60, shift=(0, 0.2, 1.0)),
        F.implode('gather', F.MAGENTA, 4.5, 0.6, life=0.35),
        F.flash('flash', F.VIOLET, 5.0, y=1.0, life=0.3, start=12),
        F.ring('ring', F.VIOLET, 0.5, 3.5, life=0.4, start=12),
        F.motes('motes', F.DEEP_VIOLET, 0, burst_n=24, life=(0.6, 1.2), radius=2.5, height=0.3, speed=(3, 7),
                gravity=1, sz=(0.3, 0.8), tex='pin-dot', start=12)],
        layers=[F.sound('hiss', 'asset.audio.combat.acid-1', 0.45, 0.7, 30, start=12)]))
    # The curse bursts every 4 s from its application (periodic damage has no event of its own),
    # so the loop holds the brand and times the burst at the end of each period.
    write_effect(k, F.effect(fx_id(k, 'cursed'), 'Cursed',
        'A violet brand ring and dark motes over the cursed; every four seconds the curse bursts from within.', 160, [
        F.halo('brand', F.VIOLET, 1.0, life=1.6, y=0.35, sz=(2.6, 3.4), bright=0.6, ends='effect', tex='ring-thick'),
        F.motes('motes', F.DEEP_VIOLET, 8, life=(0.8, 1.4), radius=0.8, height=0.3, y=4.6, speed=(0.2, 0.6),
                gravity=-1.5, sz=(0.3, 0.6), tex='pin-dot', ends='effect'),
        F.flash('flash', F.MAGENTA, 4.5, y=2.2, life=0.25, start=158),
        F.column('rays', F.VIOLET, 60, 0.15, radius=0.6, speed=(9, 15), life=(0.25, 0.45), width=(0.6, 1.1),
                 start=158),
        F.sparks('sparks', F.VIOLET, 20, speed=(5, 10), life=(0.25, 0.5), y=2.0, start=158),
        F.ring('ring', F.MAGENTA, 0.5, 2.4, life=0.3, start=158)],
        layers=[F.sound('pop', 'asset.audio.combat.magic-3', 0.6, 0.8, 20, start=158)], loop=True))
    write_ability(k, spell(k, a + 'curse-mark', 'point', ['enemy'], cells(575), [
        status('curse', rp('duration'), periodic={'intervalTicks': 160, 'damage': rp('tick'), 'damageType': 'spell',
                                                  'scale': {'source': 'recipient', 'stat': 'damageTaken',
                                                            'ticks': 160, 'permille': rp('echo')}})],
        params=dict(duration=[ticks(12) + 2] * 4, tick=[20, 40, 60, 80], echo=[160, 240, 320, 400]),
        radius=cells(180) + 1, prepare=14, recover=12, mana=[105, 110, 115, 120], cooldown=[30, 26, 22, 18],
        visible=False,
        effects=[bind('cast', fx_id(k, 'curse-cast'), 'released', radius=False),
                 bind('mark', fx_id(k, 'cursed'), 'statusApplied', status='curse', lasting=True)]))

    # --- Bone Ward: channels a ward that fires strong bolts at enemies ---------------------
    write_effect(k, F.effect(fx_id(k, 'ward-rise'), 'Bone ward rises',
        'The ward bursts from the ground: a violet column, bone shards and a turning sigil.', 70, [
        F.shade('under', 10.0, 1.6, 0.55),
        F.flash('flash', F.VIOLET, 9.0, y=2.0, life=0.35),
        F.column('column', F.VIOLET, 70, 0.5, radius=0.9, speed=(16, 28), life=(0.4, 0.7), width=(1.0, 2.2)),
        F.ring('shock', F.MAGENTA, 0.6, 6.0, life=0.5, tex='ring-thick'),
        F.ring('smear', F.VIOLET, 0.6, 5.0, life=0.3, rate=30, dur=0.35, bright=0.5),
        F.shards('bones', F.BONE, 16, radius=0.6, speed=(8, 14), life=(0.5, 1.0), sz=0.9, tex='pin-dot'),
        F.sparks('sparks', F.MAGENTA, 40, speed=(10, 18), life=(0.3, 0.8), y=1.0, gravity=-8),
        F.debris('clods', F.STONE, 10, radius=0.8, speed=(6, 11))],
        layers=[F.light('light', '#9a6cff', 12, 3.0, 9.0, 24),
                F.sound('rise', 'asset.audio.spells.frost-impact', 0.7, 0.55, 50)]))
    write_effect(k, F.effect(fx_id(k, 'ward-loop'), 'Bone ward',
        'A skull-lantern of violet flame on the ward, a sigil turning under it, sparks and souls rising.', 80, [
        F.decal('sigil', 'bloom-sigil', 9.0, 2.0, F.VIOLET, 0.85, spin_speed=40, shift=(0, 0.2, 0.6), sustain=True),
        F.swirl('swirl', F.DEEP_VIOLET, 6.0, 2.0, speed=-90, sustain=True, a=0.7),
        F.layer('fire', 'Violet flame', F.stream(26, (0.4, 0.7), ends='effect', fade=0.3),
                F.shape('sphere', 3.4, 0.35), F.launch('up', (1.5, 3.5)), F.physics(4.0, 1.0),
                F.size([(0, 0.6), (0.3, 1.0), (1, 0.4)], 1.4, 2.2),
                F.colour([(0, [1.0, 0.8, 1.2, 0]), (0.25, [0.9, 0.6, 1.4, 0.9]), (1, [0.4, 0.2, 0.9, 0])], 0.9, 1.3,
                         shift=(0, 0.1, 0.4)), F.spin(-10, 10), F.flip(play='rate', start='random'),
                F.board('fire-loop', soft=0.3)),
        F.orb('heart', F.MAGENTA, 3.0, y=3.6, life=2.0, bright=0.7, follow=True),
        F.motes('souls', F.VIOLET, 10, life=(1.0, 1.6), radius=2.5, height=0.4, y=0.4, speed=(2, 4), gravity=2,
                sz=(0.4, 0.9), spin_orbit=(60, 140), ends='effect'),
        F.halo('pulse', F.VIOLET, 0.7, life=1.6, y=0.4, sz=(4.0, 9.0), bright=0.5, ends='effect')],
        layers=[F.light('light', '#9a6cff', 10, 3.5, 5.0, 80, sustain=True)], loop=True))
    write_effect(k, F.effect(fx_id(k, 'ward-bolt'), 'Ward bolt', 'A violet bone dart and its spark trail.', 40, [
        F.layer('head', 'Head', F.stream(30, (0.08, 0.16)), F.shape('point', 0.0), F.size(F.POP, 1.4),
                F.colour(F.hot(F.MAGENTA), 1.5, shift=(0, 0.2, 2.0)), F.board('soft-dot-tight')),
        F.layer('trail', 'Trail', F.stream(90, (0.2, 0.35)), F.shape('sphere', 0.0, 0.12),
                F.launch('random', (0.2, 0.8)), F.size(F.SHRINK, 0.45),
                F.colour(F.hot(F.VIOLET), 1.0, 3.0, shift=(0, 0.2, 1.5)), F.board('pin-dot'))]))
    write_effect(k, F.effect(fx_id(k, 'ward-hit'), 'Ward hit', 'A small violet crack of light on the struck.', 20, [
        F.flash('flash', F.MAGENTA, 2.2, y=2.0, life=0.18),
        F.sparks('sparks', F.VIOLET, 12, speed=(5, 9), life=(0.2, 0.4), y=2.0)]))
    ward_units(k)
    write_ability(k, spell(k, a + 'bone-ward', 'point', ['enemy'], cells(600), [
        {'op': 'summon', 'target': 'point', 'amount': 1,
         'definition': {'byRank': [f'unit.lanes.hexbeetle-bone-ward-{i}' for i in (1, 2, 3)]},
         'maxActive': 1, 'replace': False, 'radius': 1, 'endsWithCaster': True, 'endsWithChannel': True,
         'grants': ['warded']}],
        params=dict(waves=[32, 32, 32]), radius=1, prepare=14, recover=10, mana=[200, 250, 300],
        cooldown=[80, 70, 60], visible=False, animations=('plant', 'plant', 'plant', 'chant'),
        extra={'cast': None,
               'statuses': [status('warded', 0, polarity='positive', dispel=False, lifetime='untilDeath',
                                   modifiers={'invulnerable': True}, spellImmunity='all')]},
        effects=[bind('rise', fx_id(k, 'ward-rise'), 'summoned'),
                 bind('ward', fx_id(k, 'ward-loop'), 'statusApplied', status='warded', lasting=True)]))
    doc = OUT[f'abilities/heroes/{k}/bone-ward.json']
    doc['cast'] = {'prepareTicks': 14, 'recoverTicks': 10, 'channel': {'waves': rp('waves'), 'intervalTicks': 10},
                   'cost': {'resource': 'mana', 'amount': rp('mana'), 'commit': 'release'},
                   'cooldown': {'ticks': rp('cooldown'), 'start': 'release', 'scope': 'ability'},
                   'cancelBeforeRelease': 'refund', 'revalidateAtRelease': REVALIDATE}

    TEXT[k] = {'name': 'Hexbeetle', 'description': 'Support. Stuns in chains, mends, curses, plants a deadly ward.',
               'bouncing-gourd': ('Bouncing Gourd', 'A gourd that bounces between enemies, stunning each.'),
               'mending-chant': ('Mending Chant', 'Toggle: heals nearby allies. Drains mana.'),
               'curse-mark': ('Curse Mark', 'Curses enemies. Each burst echoes the damage they took.'),
               'bone-ward': ('Bone Ward', 'Channel: plants a ward that shoots fierce bolts.'),
               'units': {f'unit.lanes.hexbeetle-bone-ward-{i}.{f}': w for i in (1, 2, 3)
                         for f, w in (('name', 'Bone Ward'), ('description', 'Shoots fierce bolts.'))}}
    icon(k, 'bouncing-gourd', 'ability', 'Bouncing Gourd',
         'BOUNCING GOURD: a round bone-white gourd with a cracked lid in mid-flight on a diagonal, a short violet '
         'motion arc behind it. Only the gourd. Energy colour: violet.')
    icon(k, 'mending-chant', 'ability', 'Mending Chant',
         'MENDING CHANT: a carved wooden rattle shaken upright, three golden notes of light lifting off it in a '
         'curl. Only the rattle and the light. Energy colour: warm gold.')
    icon(k, 'curse-mark', 'ability', 'Curse Mark',
         'CURSE MARK: a glowing violet brand-sigil shaped like a cracked seed burning on dark bark, a wisp of '
         'violet smoke rising from it. Only the mark. Energy colour: violet.')
    icon(k, 'bone-ward', 'ability', 'Bone Ward',
         'BONE WARD: a tall bone stake topped with a small beetle skull whose eye sockets burn violet, violet '
         'flame licking up from the skull. Only the ward. Energy colour: violet.')
    return {'body': 'unit.ants.royal-alchemist', 'base': [34, 0], 'speed': 8.0, 'modelScale': 4.5,
            'combat': {'range': round(600 / R, 1), 'projectile': {'speed': round(1200 / R)},
                       'attack': {'windupTicks': 16, 'recoveryTicks': 16, 'rangeBuffer': 0.375}},
            'attributes': {'primary': 'int', 'str': [18, 2.3], 'agi': [13, 1.4], 'int': [22, 3.3]},
            'abilities': [a + 'bouncing-gourd', a + 'mending-chant', a + 'curse-mark', a + 'bone-ward'],
            'ai': {a + 'bouncing-gourd': {'preference': 'enemy', 'intervalTicks': 20},
                   a + 'mending-chant': {'preference': 'wounded-ally', 'intervalTicks': 40, 'threatRadius': 14},
                   a + 'curse-mark': {'preference': 'enemy', 'intervalTicks': 30},
                   a + 'bone-ward': {'preference': 'enemy', 'intervalTicks': 40}},
            'presentation': {'projectile': None, 'projectileSocket': 'socket_hand_r',
                             'launchEffect': 'effect.neutral.violet-sporeling-bolt',
                             'impactEffect': 'effect.neutral.violet-sporeling-burst'}}


def ward_units(k):
    for i, dmg in enumerate([90, 140, 190], 1):
        OUT[f'units/summons/hexbeetle-bone-ward-{i}.json'] = {
            'id': f'unit.lanes.hexbeetle-bone-ward-{i}', 'model': 'asset.models.environment.meadow-stick-a',
            'icon': 'asset.portraits.units.lanes-hexbeetle', 'creation': None,
            'body': {'maxHp': 100, 'armor': 0, 'armorType': 'light'}, 'vision': 12, 'behaviorSets': [],
            'behaviors': {'combat': {'damage': dmg, 'damageType': 'hero', 'range': round(600 / R, 1),
                                     'cooldownTicks': 9, 'aggroRange': 10,
                                     'attack': {'windupTicks': 2, 'recoveryTicks': 2, 'rangeBuffer': 0.375},
                                     'projectile': {'speed': 22}, 'targets': ['ground', 'air']}},
            'level': 1, 'supplyCost': 0, 'bounty': [], 'experienceYield': 0,
            'dimensions': {'radius': 0.4, 'height': 3.0, 'formationSpacing': 1.0}, 'modelScale': 2.0,
            'presentation': {'launchEffect': fx_id(k, 'ward-bolt'), 'impactEffect': fx_id(k, 'ward-hit'),
                             'sounds': [{'sound': 'sound.combat.magic', 'on': 'impact'}]},
            'selectable': False}


# =======================================================================================
# Frostweaver (Lich)
# =======================================================================================

# Frostweaver's cold: bluer than the cyan night ground, so frost stays frost under the moon.
COLD = [0.38, 0.6, 1.8]
COLD_WHITE = [1.1, 1.3, 1.85]
LURE = [0.75, 0.38, 1.7]


def frostweaver():
    k = 'frostweaver'
    a = 'ability.lanes.frostweaver.'
    chill = slowed(k, COLD)

    # --- Rime Burst ----------------------------------------------------------------------
    # Night pass (2026-11-23): faint on the cyan night ground (a 4 m ring, pale cyan, gone in 0.4 s).
    # Now a dark cold pool under it, a blue-white star of frost on the ground, a bigger brighter shock
    # ring, heavier ice and rime glints that linger a second.
    write_effect(k, F.effect(fx_id(k, 'rime-burst'), 'Rime burst',
        'Frost bursts on the target: a white flash, an icy shock ring, ice shards and freezing mist.', 60, [
        F.shade('under', 9.0, 1.2, 0.55),
        F.flash('flash', COLD_WHITE, 9.0, y=2.0, life=0.3, shift=2.0),
        F.orb('core', COLD, 6.0, y=2.0, life=0.6, bright=1.0, shift=1.2),
        F.ring('shock', COLD, 0.5, 5.5, life=0.45, tex='ring-thick', shift=2.6, bright=1.3),
        F.ring('smear', COLD_WHITE, 0.5, 4.8, life=0.3, rate=30, dur=0.3, bright=0.55, shift=1.5),
        F.decal('star', 'burst-flash', 8.0, 1.1, F.mul(COLD, 0.8), 0.9, y=0.16, shift=(0, 0.3, 1.6), fout=0.5),
        F.shards('ice', COLD_WHITE, 30, radius=0.8, speed=(8, 15), life=(0.5, 1.1), sz=1.6, angle=50, shift=1.6),
        F.column('spikes', COLD, 70, 0.2, radius=1.8, speed=(14, 24), life=(0.3, 0.5), width=(0.8, 1.5),
                 tex='soft-beam-thin', bright=(1.5, 3.0), inner=0.3, shift=1.6),
        F.sparks('glints', COLD, 30, speed=(6, 12), life=(0.3, 0.7), y=1.6, gravity=-4, shift=2.0),
        F.motes('rime', COLD_WHITE, 0, burst_n=26, life=(0.9, 1.6), radius=3.2, height=2.0, y=0.4,
                speed=(0.3, 1.2), gravity=0.6, sz=(0.4, 0.9), tex='star-glint', shift=1.5, bright=(1.5, 4.0)),
        F.smoke('mist', [0.5, 0.62, 0.85], 0.45, 0, 0, burst_n=10, life=(0.8, 1.4), radius=2.0, y=0.6,
                sz=(2.0, 5.0), rise=(0.3, 1.0)),
        F.decal('frost', 'ring-wispy', 8.0, 1.4, F.mul(COLD, 0.8), 0.9, shift=(0, 0.2, 0.8))],
        layers=[F.light('light', '#a8c8ff', 12, 2.0, 9.0, 18),
                F.sound('crack', 'asset.audio.spells.frost-impact', 0.7, 1.1, 40)]))
    write_effect(k, F.effect(fx_id(k, 'cast-frost'), 'Frost cast', 'Cold light gathers at the hands.', 20, [
        F.orb('glow', F.FROST, 3.0, y=3.2, life=0.4, bright=0.9),
        F.motes('motes', F.ICE, 0, burst_n=12, life=(0.3, 0.5), kind='sphere', y=3.2, radius=1.2,
                speed=(1, 2), gravity=0, sz=(0.2, 0.5), direction='outward')]))
    write_ability(k, spell(k, a + 'rime-burst', 'unit', ['enemy'], cells(600), [
        damage(rp('blast')),
        damage(rp('area'), query=around('target', cells(200))),
        status('chill', ticks(4), query=around('target', cells(200)),
               rankedModifiers={'moveSpeedPermille': rp('slow'), 'attackSpeedPermille': rp('attackSlow')})],
        params=dict(blast=[50, 100, 150, 200], area=[100, 150, 200, 250], slow=[-300] * 4,
                    attackSlow=[-200, -300, -400, -500]),
        prepare=18, recover=12, mana=[125, 140, 155, 170], cooldown=[8] * 4,
        effects=[bind('cast', fx_id(k, 'cast-frost'), 'released', 'caster'),
                 bind('burst', fx_id(k, 'rime-burst'), 'released'),
                 bind('chill', chill, 'statusApplied', status='chill', lasting=True)]))

    # --- Frost Mantle --------------------------------------------------------------------
    write_effect(k, F.effect(fx_id(k, 'mantle'), 'Frost mantle',
        'An icy shell of light around the shielded, snowflakes orbiting it.', 80, [
        F.layer('shell', 'Ice shell', F.stream(3, (0.9, 1.1), ends='effect', fade=0.4), F.shape('point', 2.4),
                F.size([(0, 0.9), (0.5, 1.0), (1, 0.95)], 6.0), F.colour(F.hold(F.mul(F.FROST, 0.55), 0.5, 0.3, 0.6)),
                F.spin(0, 360, -20, 20), F.board(F.VFX + 'shell')),
        F.motes('flakes', F.ICE, 16, life=(0.8, 1.3), kind='ring', radius=2.0, inner=0.95, height=3.0, y=0.6,
                speed=(0.2, 0.8), gravity=0.0, sz=(0.4, 0.8), spin_orbit=(120, 200), ends='effect',
                tex='cross-glint'),
        F.halo('base', F.FROST, 1.0, life=1.5, y=0.3, sz=(3.0, 4.5), bright=0.5, ends='effect')],
        layers=[F.light('light', '#a8d8ff', 6, 2.0, 2.0, 80, sustain=True)], loop=True))
    write_effect(k, F.effect(fx_id(k, 'mantle-on'), 'Frost mantle forms', 'Frost closes in round the shielded.', 30, [
        F.implode('close', F.FROST, 4.0, 1.0, life=0.4),
        F.flash('flash', F.ICE, 4.5, y=2.4, life=0.3, start=10),
        F.shards('ice', F.ICE, 12, radius=1.2, speed=(3, 6), life=(0.4, 0.7), sz=0.8, start=10)],
        layers=[F.sound('chime', 'asset.audio.spells.frost-impact', 0.45, 1.5, 30)]))
    write_effect(k, F.effect(fx_id(k, 'mantle-bite'), 'Frost bite', 'Ice spikes bite back at an attacker.', 24, [
        F.flash('flash', F.ICE, 3.0, y=2.0, life=0.2),
        F.shards('spikes', F.ICE, 10, radius=0.4, speed=(5, 9), life=(0.3, 0.5), sz=0.8, angle=60, y=1.5)]))
    write_ability(k, spell(k, a + 'frost-mantle', 'unit', ['ally'], cells(1000), [
        status('mantle', ticks(6), polarity='positive', dispel=True,
               damageTakenPermille={t: rp('guard') for t in ('melee', 'piercing', 'hero', 'siege')})],
        params=dict(guard=[600, 550, 500, 450], bite=[20, 30, 40, 50]), allow_self=True,
        prepare=16, recover=10, mana=[100, 110, 120, 130], cooldown=[20, 18, 16, 14],
        extra={'triggers': [{'id': 'bite', 'event': 'weaponDamaged', 'whileStatus': 'mantle', 'operations': [
            damage(rp('bite')),
            status('bitten', ticks(2), modifiers={'moveSpeedPermille': -300, 'attackSpeedPermille': -200})]}]},
        effects=[bind('cast', fx_id(k, 'cast-frost'), 'released', 'caster'),
                 bind('form', fx_id(k, 'mantle-on'), 'statusApplied', status='mantle'),
                 bind('mantle', fx_id(k, 'mantle'), 'statusApplied', status='mantle', lasting=True),
                 bind('bite', fx_id(k, 'mantle-bite'), 'damaged'),
                 bind('bitten', chill, 'statusApplied', status='bitten', lasting=True)]))

    # --- Lure ----------------------------------------------------------------------------
    # Night pass (2026-11-23): the gaze's beam layers were streams, but Beam places a particle by its
    # spawn index over the batch, so a stream's particles after the first two lay far past the
    # target, off screen. The gaze is now bursts in a short loop held by the lured status (as the
    # thorn hook's line), a violet ribbon with a cold core, beads, drawn motes and a grip at the feet.
    BEAM = dict(fy=3.2, ty=2.5)
    write_effect(k, F.effect(fx_id(k, 'lure-gaze'), 'Lure',
        'A cold violet gaze binds the victim; motes stream from it into the caster.', 10, [
        F.layer('beam', 'Gaze', F.burst(30, (0.26, 0.26)), F.beam(0.3, 2.0, 2.5, 0.04, **BEAM),
                F.size(F.FLAT, 1.6), F.colour(F.hold(LURE, 1.0, 0.15, 0.85), 1.0, shift=(0, 0.2, 1.4)),
                F.ribbon('soft-dot-tight')),
        F.layer('core', 'Gaze core', F.burst(30, (0.26, 0.26)), F.beam(0.08, 1.0, 1.0, 0.02, **BEAM),
                F.size(F.FLAT, 0.4), F.colour(F.hold(COLD_WHITE, 1.0, 0.15, 0.85), 1.0, shift=(0, 0.1, 2.0)),
                F.ribbon('soft-dot-tight')),
        F.layer('beads', 'Beads', F.burst(12, (0.26, 0.26)), F.beam(0.4, 2.0, 2.5, 0.25, **BEAM),
                F.size(F.TWINKLE, 0.8, 1.4), F.colour(F.hold(LURE, 1.0, 0.2, 0.8), 1.5, 3.0, shift=(0, 0.2, 2.0)),
                F.spin(), F.board('star-glint')),
        F.layer('flow', 'Drawn motes', F.stream(30, (0.5, 0.8)),
                F.path('target', 'caster', 2.5, 3.2, arc=1.0), F.size(F.TWINKLE, 0.8, 1.3),
                F.colour(F.soft(LURE, 0.2), 1.5, 3.0, shift=(0, 0.2, 1.8)), F.spin(), F.board('star-glint')),
        F.layer('grip', 'Grip', F.stream(5, (0.6, 0.6)), F.path('target', 'target', 0.3, 0.3),
                F.size([(0, 1.3), (1, 0.6)], 6.5), F.spin(0, 360, 160, 160),
                F.colour(F.late(LURE, 0.6), 0.9, shift=(0, 0.2, 1.4)), F.board('swirl-blur', facing='ground', soft=0.4))],
        loop=True))
    write_effect(k, F.effect(fx_id(k, 'lured'), 'Lured', 'A violet spiral over the lured head.', 40, [
        F.swirl('eye', LURE, 3.4, 1.0, speed=240, y=5.0, sustain=True, a=1.0, tex='swirl-blur', shift=1.4),
        F.motes('motes', LURE, 12, life=(0.5, 0.8), radius=1.2, height=2.5, y=1.0, speed=(0.5, 1.0),
                gravity=1.0, sz=(0.4, 0.7), tex='star-glint', shift=1.5)], loop=True))
    write_ability(k, spell(k, a + 'lure', 'unit', ['enemy'], [6, 7, 7, 8], [
        status('lured', 8, stun=True, dispel=False),
        {'op': 'pull', 'target': 'target', 'amount': rp('drag'), 'toward': 'caster', 'minDistance': 2.5},
        {'op': 'drain', 'target': 'target', 'resource': 'mana', 'amount': 0, 'restoreCaster': True,
         'damageType': 'spell', 'scale': {'source': 'recipient', 'stat': 'maxMana', 'permille': rp('drain')}}],
        params=dict(waves=[16, 19, 22, 25], drag=[14, 14, 15, 15], drain=[4, 6, 8, 10]),
        prepare=12, recover=8, mana=[75, 85, 95, 105], cooldown=[30, 26, 22, 18],
        animations=('channel_pull', 'channel_pull', 'idle', 'channel_pull'),
        effects=[bind('gaze', fx_id(k, 'lure-gaze'), 'statusApplied', status='lured', lasting=True),
                 bind('lured', fx_id(k, 'lured'), 'statusApplied', status='lured', lasting=True)]))
    doc = OUT[f'abilities/heroes/{k}/lure.json']
    doc['cast']['channel'] = {'waves': rp('waves'), 'intervalTicks': 4, 'tetherRange': 10}

    # --- Frost Chain (ultimate) ----------------------------------------------------------
    # Night pass (2026-11-23): it reads, but small for an ultimate on the cyan night ground. Bigger
    # launch (a frost spiral at his hands), a heavier orb, and each hop a full nova: a dark cold
    # pool, a 7 m ring, a frost star on the ground, a burst of ice and spikes, rime that lingers.
    write_effect(k, F.effect(fx_id(k, 'chain-launch'), 'Frost chain launch',
        'A frost orb gathers overhead and is hurled: a cold flash and a ring of frost.', 40, [
        F.flash('flash', COLD_WHITE, 10.0, y=4.0, life=0.35, shift=2.0),
        F.orb('glow', COLD, 7.0, y=4.0, life=0.7, bright=1.0, shift=1.2),
        F.ring('ring', COLD, 0.5, 6.0, life=0.45, tex='ring-thick', shift=2.4, bright=1.2),
        F.spiral('spiral', COLD_WHITE, 60, 0.4, radius=2.2, height=1.0, speed=(4, 8), life=(0.5, 0.9),
                 sz=(0.5, 1.1), gravity=8.0, shift=1.6, bright=(1.5, 3.5)),
        F.sparks('sparks', COLD, 40, speed=(9, 16), life=(0.3, 0.7), y=4.0, gravity=-6, shift=2.0)],
        layers=[F.light('light', '#a8c8ff', 12, 4.0, 8.0, 16)]))
    write_effect(k, F.effect(fx_id(k, 'chain-hop'), 'Frost chain hop',
        'The frost orb streaks in from its last victim and bursts in a frost nova.', 56, [
        F.shade('under', 10.0, 1.3, 0.55, start=8),
        F.flash('flash', COLD_WHITE, 9.0, y=2.2, life=0.3, start=8, shift=2.2),
        F.orb('core', COLD, 6.5, y=2.2, life=0.6, bright=1.0, start=8, shift=1.2),
        F.ring('nova', COLD, 0.5, 7.0, life=0.5, tex='ring-thick', shift=2.6, bright=1.3, start=8),
        F.ring('smear', COLD_WHITE, 0.5, 6.0, life=0.3, rate=30, dur=0.3, bright=0.55, shift=1.5, start=8),
        F.decal('star', 'burst-flash', 9.0, 1.2, F.mul(COLD, 0.8), 0.9, y=0.16, shift=(0, 0.3, 1.6), fout=0.5,
                start=8),
        F.shards('ice', COLD_WHITE, 28, radius=0.8, speed=(8, 14), life=(0.5, 1.0), sz=1.5, angle=55, start=8,
                 shift=1.6),
        F.column('spikes', COLD, 90, 0.25, radius=1.6, speed=(18, 30), life=(0.3, 0.5), width=(0.9, 1.6),
                 tex='soft-beam-thin', bright=(1.5, 3.0), inner=0.3, start=8, shift=1.6),
        F.sparks('glints', COLD, 30, speed=(7, 13), life=(0.3, 0.6), y=2.0, gravity=-4, start=8, shift=2.0),
        F.motes('rime', COLD_WHITE, 0, burst_n=24, life=(0.9, 1.5), radius=3.5, height=2.0, y=0.4,
                speed=(0.3, 1.2), gravity=0.6, sz=(0.4, 0.9), tex='star-glint', shift=1.5, bright=(1.5, 4.0), start=8),
        F.smoke('mist', [0.5, 0.62, 0.85], 0.4, 0, 0, burst_n=10, life=(0.7, 1.2), radius=1.8, y=0.6,
                sz=(2.0, 5.0), rise=(0.3, 1.0), start=8)],
        layers=[F.missile('orb', '#e0ecff', '#ffffff', 2.4, 8, arc=0.8, height=2.4, intensity=3.0),
                F.missile('orb-glow', '#6f9cff', '#d8e6ff', 5.5, 8, arc=0.8, height=2.4, intensity=1.3),
                F.tail('trail', 'orb', '#8fb4ff', 1.6, 8, life=12),
                F.trail_motes('motes', 'orb', '#e8f0ff', '#6f9cff', 8, rate=100, sz=0.4),
                F.light('light', '#a8c8ff', 12, 2.4, 8.0, 16, start=8),
                F.sound('crack', 'asset.audio.spells.frost-impact', 0.65, 1.0, 40, start=8)]))
    write_ability(k, spell(k, a + 'frost-chain', 'unit', ['enemy'], cells(750), [
        damage(rp('damage')),
        status('frozen', ticks(2.5), modifiers={'moveSpeedPermille': -650, 'attackSpeedPermille': -650})],
        params=dict(damage=[280, 370, 460]),
        prepare=16, recover=16, mana=[140, 200, 260], cooldown=[100, 80, 60],
        animations=('throw', 'throw', 'throw'),
        extra={'delivery': {'kind': 'chain', 'bounces': 11, 'radius': cells(600), 'intervalTicks': 16,
                            'retentionPermille': 1000, 'repeatTargets': True}},
        effects=[bind('launch', fx_id(k, 'chain-launch'), 'released', 'caster'),
                 bind('hop', fx_id(k, 'chain-hop'), 'impact'),
                 bind('frozen', chill, 'statusApplied', status='frozen', lasting=True)]))

    TEXT[k] = {'name': 'Frostweaver', 'description': 'Caster. Freezes, shields friends, lures foes, chains the frost.',
               'rime-burst': ('Rime Burst', 'Frost bursts on an enemy and around it, slowing.'),
               'frost-mantle': ('Frost Mantle', 'Shields an ally. Its attackers are hurt and slowed.'),
               'lure': ('Lure', 'Channel: draws an enemy toward you and drains its mana.'),
               'frost-chain': ('Frost Chain', 'A frost orb that bounces between enemies again and again.')}
    icon(k, 'rime-burst', 'ability', 'Rime Burst',
         'RIME BURST: a burst of jagged pale-blue ice crystals exploding outward from a white-hot frozen core. '
         'Only the burst. Energy colour: cold blue-white.')
    icon(k, 'frost-mantle', 'ability', 'Frost Mantle',
         'FROST MANTLE: a rounded shell of clear blue ice like a cloak of frost, its rim glittering, seen from the '
         'front. Only the shell. Energy colour: cold blue-white.')
    icon(k, 'lure', 'ability', 'Lure',
         'LURE: a single spider eye glowing cold violet, a thin violet thread of light spiralling into it from the '
         'lower right. Only the eye and the thread. Energy colour: violet.')
    icon(k, 'frost-chain', 'ability', 'Frost Chain',
         'FROST CHAIN: a glowing white-blue frost orb with three short jagged bounce trails zig-zagging behind it '
         'on a diagonal. Only the orb and its trails. Energy colour: cold blue-white.')
    return {'body': 'unit.ants.royal-alchemist', 'base': [26, 1], 'speed': 7.9, 'modelScale': 4.5,
            'combat': {'range': round(550 / R, 1), 'projectile': {'speed': round(900 / R)},
                       'attack': {'windupTicks': 18, 'recoveryTicks': 14, 'rangeBuffer': 0.375}},
            'attributes': {'primary': 'int', 'str': [20, 2.0], 'agi': [15, 2.0], 'int': [24, 3.5]},
            'abilities': [a + 'rime-burst', a + 'frost-mantle', a + 'lure', a + 'frost-chain'],
            'ai': {a + 'rime-burst': {'preference': 'enemy', 'intervalTicks': 20},
                   a + 'frost-mantle': {'preference': 'wounded-ally', 'intervalTicks': 30},
                   a + 'lure': {'preference': 'enemy', 'intervalTicks': 40},
                   a + 'frost-chain': {'preference': 'enemy', 'intervalTicks': 30}},
            'presentation': {'projectile': None, 'projectileSocket': 'socket_hand_r',
                             'launchEffect': 'effect.neutral.dew-sprite-bolt',
                             'impactEffect': 'effect.neutral.dew-sprite-burst'}}


# =======================================================================================
# Quillback (Bristleback)
# =======================================================================================

def quillback():
    k = 'quillback'
    a = 'ability.lanes.quillback.'

    # Night pass (2026-11-23): the gob was a 1.2 m alpha blob of grey-violet slime, invisible on the
    # dark ground. Now a glowing lilac gob with a hot gloss, a ribbon trail and lit drips; the splat
    # throws lit goo and leaves a sheened puddle.
    GOO = [0.5, 0.34, 0.85]
    GOO_LIT = [0.95, 0.62, 1.55]
    write_effect(k, F.effect(fx_id(k, 'gob-flight'), 'Slime gob', 'A glossy gob of slime and its dripping trail.', 40, [
        F.layer('aura', 'Gob glow', F.stream(30, (0.12, 0.2)), F.shape('point', 0.0, follow='emitter'),
                F.size(F.POP, 3.2), F.colour(F.soft(GOO_LIT, 0.2, 0.9), 1.0, shift=(0, 0.3, 1.2)),
                F.board('soft-dot-wide')),
        F.layer('blob', 'Gob', F.stream(30, (0.1, 0.16)), F.shape('point', 0.0, follow='emitter'),
                F.size([(0, 0.8), (0.5, 1.05), (1, 0.9)], 1.6, 1.9), F.spin(0, 360, -200, 200),
                F.colour([(0, GOO + [0]), (0.2, GOO + [1]), (1, GOO + [0.6])]),
                F.board(F.VFX + 'mote', blend='alpha')),
        F.layer('gloss', 'Gloss', F.stream(30, (0.1, 0.14)), F.shape('point', 0.0, follow='emitter', offset=[0.2, 0.3, 0.0]),
                F.size(F.POP, 0.9), F.colour(F.soft([1.6, 1.4, 1.9], 0.2), 1.0, shift=(0, 0.2, 2.5)), F.board('star-glint')),
        F.layer('trail', 'Slime trail', F.stream(60, (0.3, 0.3)), F.shape('point', 0.0),
                F.size([(0, 1.0), (1, 0.25)], 1.1),
                F.colour([(0, GOO_LIT + [0.9]), (0.4, GOO + [0.6]), (1, F.mul(GOO, 0.4) + [0])], shift=(0, 0.25, 1.0)),
                F.ribbon(F.VFX + 'wake', tiling=2.0)),
        F.layer('drips', 'Drips', F.stream(50, (0.35, 0.6)), F.shape('sphere', 0.0, 0.4), F.launch('random', (0.3, 1.2)),
                F.physics(-16, 0.2), F.size(F.SHRINK, 0.55, 0.8, stretch=0.04),
                F.colour([(0, GOO_LIT + [1]), (0.5, GOO + [0.9]), (1, F.mul(GOO, 0.5) + [0])], 1.0, 2.0,
                         shift=(0, 0.2, 0.8)),
                F.board('soft-dot-tight', facing='velocity'))],
        layers=[F.sound('spit', 'asset.audio.combat.acid-2', 0.45, 1.2, 20)]))
    write_effect(k, F.effect(fx_id(k, 'gob-splat'), 'Slime splat', 'The gob splatters over its victim.', 40, [
        F.flash('flash', GOO_LIT, 4.5, y=2.0, life=0.25, tex='soft-dot-wide', shift=1.5),
        F.ring('ring', GOO_LIT, 0.5, 3.2, life=0.35, tex='ring-thick', shift=1.2, y=0.4),
        F.layer('goo', 'Goo', F.burst(24, (0.45, 0.8)), F.shape('sphere', 2.0, 0.4), F.launch('outward', (5, 10)),
                F.physics(-20, 1.0), F.bounce(0.1, 0.9), F.size([(0, 0.5), (0.1, 1.0), (1, 0.8)], 0.7, 1.4, stretch=0.04),
                F.colour([(0, GOO + [0]), (0.05, GOO + [1]), (1, GOO + [0])]),
                F.board(F.VFX + 'mote', blend='alpha', facing='velocity')),
        F.layer('lit', 'Lit drops', F.burst(18, (0.35, 0.6)), F.shape('sphere', 2.0, 0.3), F.launch('outward', (6, 11)),
                F.physics(-20, 1.2), F.size(F.SPARK, 0.5, 0.8, stretch=0.05),
                F.colour(F.hot(GOO_LIT, 0.06), 1.0, 2.5, shift=(0, 0.3, 1.5)), F.board('soft-dot-tight', facing='velocity')),
        F.decal('puddle', F.VFX + 'mote', 4.0, 1.6, GOO, 0.75, blend='alpha'),
        F.decal('sheen', 'ring-wispy', 3.4, 1.4, F.mul(GOO_LIT, 0.6), 0.7, y=0.15, spin_speed=40)],
        layers=[F.sound('splash', 'asset.audio.combat.acid-3', 0.5, 1.0, 20)]))
    write_effect(k, F.effect(fx_id(k, 'gooed'), 'Gooed', 'Slime drips off a gooed unit.', 60, [
        F.layer('drips', 'Drips', F.stream(14, (0.5, 0.8)), F.shape('cylinder', 2.8, 0.9, 0, 1.5, follow='emitter'),
                F.launch('random', (0.0, 0.3)), F.physics(-9, 0.5), F.size(F.BUMP, 0.5, 0.8, stretch=0.05),
                F.colour([(0, GOO_LIT + [1]), (0.6, GOO + [0.9]), (1, GOO + [0])], 1.0, 1.6, shift=(0, 0.2, 0.6)),
                F.board('soft-dot-tight', facing='velocity')),
        F.layer('stain', 'Goo stain', F.stream(1.2, (1.4, 1.4)), F.shape('point', 0.12, follow='emitter'),
                F.size([(0, 0.85), (0.2, 1.0), (1, 1.05)], 3.4), F.spin(),
                F.colour(F.hold(GOO, 0.6, 0.2, 0.7)), F.board(F.VFX + 'mote', blend='alpha', facing='ground', soft=0.3)),
        F.halo('sheen', GOO_LIT, 0.8, life=1.6, y=0.3, sz=(2.6, 3.4), bright=0.45)], loop=True))
    write_ability(k, spell(k, a + 'slime-gob', 'unit', ['enemy'], cells(600), [
        status('goo', ticks(5), stacking={'max': 4, 'scope': 'source'},
               rankedModifiers={'armor': rp('armor'), 'moveSpeedPermille': rp('slow')})],
        params=dict(armor=[-1, -2, -2, -3], slow=[-80, -110, -140, -170]),
        prepare=12, recover=8, mana=[12, 18, 24, 30], cooldown=[1.5] * 4,
        animations=('spit', 'spit', 'spit'),
        extra={'delivery': {'kind': 'projectile', 'speed': round(1000 / R, 1)}},
        effects=[bind('flight', fx_id(k, 'gob-flight'), 'projectile', delivery=True),
                 bind('splat', fx_id(k, 'gob-splat'), 'impact'),
                 bind('gooed', fx_id(k, 'gooed'), 'statusApplied', status='goo', lasting=True)]))

    write_effect(k, F.effect(fx_id(k, 'quill-burst'), 'Quill burst',
        'Quills sprayed out in every direction, a dusty shock ring rolling after them.', 50, [
        F.flash('flash', F.CREAM, 6.0, y=2.2, life=0.25, shift=1.5),
        F.layer('quills', 'Quills', F.burst(70, (0.35, 0.6)), F.shape('ring', 2.4, 1.2, 0.5, 1.5),
                F.launch('outward', (26, 38)), F.physics(-6, 1.2), F.size([(0, 0.5), (0.05, 1.0), (1, 0.6)], 0.4, 0.55,
                                                                        stretch=0.07),
                F.colour([(0, F.CREAM + [1]), (0.5, F.CREAM + [1]), (1, F.mul(F.RUST, 0.6) + [0])], 0.8, 1.4,
                         shift=(0, 0, 0.6)), F.board('pin-dot', facing='velocity')),
        F.ring('shock', F.CREAM, 0.8, 10.0, life=0.4, tex='ring-wispy', shift=0.4, bright=0.4),
        F.dust('dust', TAN, 0.45, 16, radius=2.0, speed=(10, 18), sz=(2.0, 5.0)),
        F.sparks('glints', F.STEEL, 20, speed=(14, 22), life=(0.25, 0.45), y=2.2, gravity=-4, shift=2.0)],
        layers=[F.sound('whoosh', 'asset.audio.combat.pierce-1', 0.7, 0.8, 20),
                F.sound('whoosh2', 'asset.audio.combat.pierce-3', 0.5, 0.65, 20, start=2)]))
    write_effect(k, F.effect(fx_id(k, 'quill-hit'), 'Quill hit', 'Quills sting the struck.', 16, [
        F.sparks('sting', F.CREAM, 8, speed=(3, 6), life=(0.15, 0.3), y=2.0, shift=1.0)]))
    write_effect(k, F.effect(fx_id(k, 'quilled'), 'Quilled', 'Quills stuck in a struck unit.', 60, [
        F.layer('quills', 'Stuck quills', F.stream(4, (0.9, 1.2), ends='effect', fade=0.3),
                F.shape('sphere', 2.6, 1.0, 0.9, fill='surface'), F.size(F.BUMP, 0.5, 0.8, stretch=0.02),
                F.colour(F.hold(F.mul(F.CREAM, 0.8), 0.8)), F.spin(), F.board('cross-glint'))], loop=True))
    write_ability(k, spell(k, a + 'quill-burst', 'self', ['ally'], 0, [
        damage(rp('base'), query=around('caster', cells(700)), kind='spell',
               scale={'source': 'stacks', 'status': 'quills', 'permille': rp('per')}),
        status('quills', ticks(14), query=around('caster', cells(700)), dispel=False,
               stacking={'max': 10, 'scope': 'source'})],
        params=dict(base=[25, 45, 65, 85], per=[28000, 30000, 32000, 34000]), allow_self=True,
        prepare=8, recover=8, mana=[35] * 4, cooldown=[3] * 4, animations=('quill_burst', 'quill_burst', 'quill_burst'),
        effects=[bind('burst', fx_id(k, 'quill-burst'), 'released', 'caster'),
                 bind('hit', fx_id(k, 'quill-hit'), 'damaged'),
                 bind('quilled', fx_id(k, 'quilled'), 'statusApplied', status='quills', lasting=True)]))

    write_effect(k, F.effect(fx_id(k, 'spray'), 'Quill spray', 'A bristling spray of quills off his back.', 30, [
        F.layer('quills', 'Quills', F.burst(40, (0.3, 0.5)), F.shape('ring', 2.6, 1.0, 0.5, 1.2),
                F.launch('outward', (22, 32)), F.physics(-6, 1.2), F.size([(0, 0.5), (0.05, 1.0), (1, 0.6)], 0.35, 0.5,
                                                                        stretch=0.06),
                F.colour([(0, F.CREAM + [1]), (0.5, F.CREAM + [1]), (1, F.mul(F.RUST, 0.6) + [0])], 0.8, 1.2,
                         shift=(0, 0, 0.5)), F.board('pin-dot', facing='velocity')),
        F.ring('shock', F.CREAM, 0.8, 8.0, life=0.35, tex='ring-wispy', shift=1.0, bright=0.5)],
        layers=[F.sound('whoosh', 'asset.audio.combat.pierce-2', 0.5, 0.9, 20)]))
    write_ability(k, passive(k, a + 'spined-back', params=dict(back=[840, 760, 680, 600], spray=[25, 45, 65, 85]),
        extra={'combatModifiers': {'fromBehind': {'arcDegrees': 140, 'damageTakenPermille': rp('back')}},
               'triggers': [{'id': 'spray', 'event': 'damaged', 'threshold': 250, 'operations': [
                   damage(rp('spray'), query=around('caster', cells(700)))]}]},
        effects=[bind('spray', fx_id(k, 'spray'), 'damaged', 'caster'),
                 bind('hit', fx_id(k, 'quill-hit'), 'damaged')]))

    write_effect(k, F.effect(fx_id(k, 'rage'), 'Bristling rage',
        'An angry ember-red heat round him, quills glinting, steam snorting off his back.', 80, [
        F.halo('heat', F.FIRE, 1.2, life=1.3, y=0.35, sz=(3.2, 4.6), bright=0.6, ends='effect', tex='ring-thick'),
        F.layer('embers', 'Embers', F.stream(14, (0.6, 1.0), ends='effect', fade=0.3),
                F.shape('cylinder', 1.0, 1.4, 0.5, 2.5), F.launch('up', (1.5, 3.5)), F.physics(3, 0.8),
                F.turbulence(3.0, 1.0, 1.5), F.size(F.BUMP, 0.3, 0.6),
                F.colour(F.hot(F.FIRE, 0.1, 0.5), 1.0, 3.0, shift=(0, 0.2, 1.5)), F.board('pin-dot')),
        F.smoke('steam', [0.85, 0.82, 0.8], 0.25, 3, 0, life=(0.8, 1.2), radius=0.8, y=4.0, sz=(1.0, 2.6),
                rise=(1.5, 2.5))],
        layers=[F.light('light', '#ff7a3a', 6, 1.5, 2.5, 80, sustain=True)], loop=True))
    write_effect(k, F.effect(fx_id(k, 'rage-up'), 'Rage builds', 'A hot flare as the rage builds.', 24, [
        F.ring('ring', F.FIRE, 0.4, 3.0, life=0.35, tex='ring-thick'),
        F.sparks('sparks', F.FIRE, 14, speed=(5, 9), life=(0.25, 0.5), y=2.0)]))
    write_ability(k, passive(k, a + 'bristling-rage', params=dict(fury=[22, 26, 30], haste=[30, 40, 50]),
        extra={'triggers': [{'id': 'rage', 'event': 'released', 'operations': [
            status('rage', ticks(14), 'caster', 'positive', False, stacking={'max': 7, 'scope': 'ability'},
                   rankedModifiers={'damage': rp('fury'), 'moveSpeedPermille': rp('haste')})]}]},
        effects=[bind('rage', fx_id(k, 'rage'), 'statusApplied', status='rage', lasting=True),
                 bind('up', fx_id(k, 'rage-up'), 'statusApplied', status='rage')]))

    TEXT[k] = {'name': 'Quillback', 'description': 'Brawler. Gums foes up, sprays quills, grows angrier with every spell.',
               'slime-gob': ('Slime Gob', 'Slows an enemy and cracks its armour. Stacks.'),
               'quill-burst': ('Quill Burst', 'Sprays quills around him. Each new hit stings more.'),
               'spined-back': ('Spined Back', 'Takes less damage from behind. Sprays quills when hurt.'),
               'bristling-rage': ('Bristling Rage', 'Each spell he casts adds damage and speed.')}
    icon(k, 'slime-gob', 'ability', 'Slime Gob',
         'SLIME GOB: a glossy gob of thick pale-violet slime flying on a diagonal, strings of slime trailing behind '
         'it. Only the gob. Energy colour: dull violet-grey slime.')
    icon(k, 'quill-burst', 'ability', 'Quill Burst',
         'QUILL BURST: a fan of long cream-and-rust quills bursting outward from one point, sharp tips forward. '
         'Only the quills. Energy colour: cream white.')
    icon(k, 'spined-back', 'passive', 'Spined Back',
         'SPINED BACK: a round armoured caterpillar back seen from behind and above, covered in thick upright '
         'cream-and-rust quills, symmetric. Only the back.')
    icon(k, 'bristling-rage', 'passive', 'Bristling Rage',
         'BRISTLING RAGE: a furious caterpillar face front on, a dented iron helmet, glowing ember-red eyes and '
         'bristling quills raised behind it, symmetric. Only the face and quills.')
    return {'body': 'unit.ants.marshal', 'base': [28, 1], 'speed': 7.7, 'modelScale': 4.5,
            'combat': {'attack': {'windupTicks': 12, 'recoveryTicks': 16, 'rangeBuffer': 0.3}},
            'attributes': {'primary': 'str', 'str': [22, 3.0], 'agi': [17, 1.8], 'int': [14, 2.8]},
            'abilities': [a + 'slime-gob', a + 'quill-burst', a + 'spined-back', a + 'bristling-rage'],
            'ai': {a + 'slime-gob': {'preference': 'enemy', 'intervalTicks': 20},
                   a + 'quill-burst': {'preference': 'enemy', 'intervalTicks': 20},
                   a + 'spined-back': {'preference': 'enemy', 'intervalTicks': 40},
                   a + 'bristling-rage': {'preference': 'enemy', 'intervalTicks': 40}},
            'presentation': {}}


# =======================================================================================
# Dunelord (Sand King)
# =======================================================================================

# Sand at night (2026-11-23): unlit alpha dust takes the night's cool fog over it, so the old pale
# dust read grey-white; a deeper, warmer tan keeps it sand under the fog.
TAN = [0.5, 0.31, 0.14]
ROCK = [0.34, 0.27, 0.2]
SANDLIGHT = [1.5, 0.95, 0.45]
BOULDER = [0.52, 0.45, 0.37]


def dunelord():
    k = 'dunelord'
    a = 'ability.lanes.dunelord.'
    stun = stunned(k)

    # Night pass (2026-11-23): the furrow, spouts and rocks were laid with Beam along the caster→point
    # line, whose caster end follows him as he dashes onto the point, so the line shrank to nothing
    # in a quarter second. A runner now digs from where he dived to the aimed point over his dash
    # (10 ticks) and every metre it throws sand, rocks and a furrow; at the end the ground erupts. Its layers
# stay where they were born (follow off), not riding along with him.
    write_effect(k, F.effect(fx_id(k, 'lunge'), 'Sand lunge',
        'The ground erupts along his burrow: sand spouts, rocks and a dark furrow.', 60, [
        F.layer('dig', 'Burrow', F.burst(1, (0.26, 0.26)), F.path('emitter', 'target', 0.3, 0.3),
                F.emit('distance', (1, 1), 0.3, id='dig'), F.emit('death', (1, 1), id='up'), follow=False),
        F.layer('furrow', 'Furrow', F.on('dig', 'dig', (1.6, 2.2)), F.size([(0, 0.6), (0.1, 1.0), (1, 1.05)], 3.0, 4.2),
                F.spin(), F.colour(F.hold([0.07, 0.04, 0.02], 0.7, 0.05, 0.6)),
                F.board(F.VFX + 'mote', blend='alpha', facing='ground', soft=0.2), follow=False),
        F.layer('glow', 'Furrow glow', F.on('dig', 'dig', (0.5, 0.9)), F.size([(0, 0.5), (0.2, 1.0), (1, 1.1)], 2.6, 3.6),
                F.colour(F.hot(SANDLIGHT, 0.1, 0.4, 0.2), 0.5, 0.9, shift=(0, 0.2, 0.8)),
                F.board('soft-disc', facing='ground', soft=0.4), follow=False),
        F.layer('spouts', 'Sand spouts', F.on('dig', 'dig', (0.6, 1.1)), F.launch('cone', (7, 14), 22),
                F.physics(-16, 0.9), F.size([(0, 0.35), (0.3, 1.0), (1, 1.4)], 2.2, 3.8), F.spin(0, 360, -60, 60),
                F.flip(first=8, last=63), F.colour([(0, TAN + [0]), (0.08, TAN + [0.95]), (1, F.mul(TAN, 0.7) + [0])]),
                F.board('fire-smoke', blend='alpha', soft=0.6), follow=False),
        F.layer('rocks', 'Rocks', F.on('dig', 'dig', (0.8, 1.3)), F.shape('sphere', 0.3, 0.6), F.launch('cone', (7, 13), 35),
                F.physics(-30, 0.3), F.bounce(0.3, 0.6), F.size([(0, 1.0), (0.85, 1.0), (1, 0.0)], 0.8, 1.4),
                F.spin(0, 360, -600, 600), F.flip(2, 2, 0, 3, 'random'),
                F.colour([(0, ROCK + [1]), (0.85, ROCK + [1]), (1, ROCK + [0])]),
                F.board(F.VFX + 'chunk', blend='alpha'), follow=False),
        F.layer('glints', 'Grit glints', F.on('dig', 'dig', (0.3, 0.6)), F.shape('sphere', 0.3, 0.8), F.launch('cone', (8, 14), 30),
                F.physics(-14, 1.0), F.size(F.SPARK, 0.5, 0.8, stretch=0.05),
                F.colour(F.hot(SANDLIGHT, 0.06), 1.0, 3.0, shift=(0, 0.25, 1.8)), F.board('pin-dot', facing='velocity'), follow=False),
        F.layer('erupt', 'Eruption', F.on('dig', 'up', (0.8, 1.3), spray=0.15, rate=180), F.shape('disc', 0.3, 1.6),
                F.launch('cone', (10, 18), 25), F.physics(-12, 1.2), F.size([(0, 0.4), (0.3, 1.0), (1, 1.4)], 3.0, 5.0),
                F.spin(0, 360, -50, 50), F.flip(first=6, last=63),
                F.colour([(0, TAN + [0]), (0.08, TAN + [0.95]), (1, F.mul(TAN, 0.7) + [0])]),
                F.board('fire-smoke', blend='alpha', soft=1.0), follow=False),
        F.layer('ring', 'Eruption ring', F.on('dig', 'up', (0.45, 0.45)), F.shape('point', 0.4),
                F.size([(0, 0.15), (0.5, 0.85), (1, 1.0)], 9.0), F.spin(),
                F.colour(F.hot(SANDLIGHT, 0.1, 0.45), 1.0, shift=(0, 0.3, 1.2)),
                F.board('ring-wispy', facing='ground', soft=0.5), follow=False),
        dict(F.dust('dive', TAN, 0.85, 14, radius=1.2, speed=(6, 11), sz=(2.0, 4.0)), follow=False)],
        layers=[F.sound('rumble', 'asset.audio.combat.building-collapse-1', 0.55, 1.4, 40)]))
    write_effect(k, F.effect(fx_id(k, 'lunge-hit'), 'Lunge hit', 'A victim tossed up in a spray of sand.', 30, [
        F.dust('sand', TAN, 0.6, 10, radius=0.8, speed=(4, 8), sz=(1.2, 3.2)),
        F.sparks('glints', [1.4, 1.0, 0.6], 12, speed=(5, 9), life=(0.25, 0.45), y=1.5)]))
    write_ability(k, spell(k, a + 'sand-lunge', 'point', ['enemy'], [8, 9, 9, 10], [
        {'op': 'pull', 'target': 'caster', 'amount': rp('dash'), 'toward': 'point', 'minDistance': 0,
         'durationTicks': 10},
        damage(rp('damage'), query=around('caster', rp('range'), width=2.0)),
        status('stun', rp('stun'), query=around('caster', rp('range'), width=2.0), stun=True)],
        params=dict(dash=[800, 900, 900, 1000], damage=[80, 140, 200, 260], stun=[64, 72, 80, 88]),
        radius=1, prepare=12, recover=8, mana=[110, 120, 130, 140], cooldown=[11, 10, 9, 8], visible=False,
        animations=('burrow', 'burrow', 'burrow'),
        effects=[bind('lunge', fx_id(k, 'lunge'), 'released', 'caster'),
                 bind('hit', fx_id(k, 'lunge-hit'), 'damaged'),
                 bind('stun', stun, 'statusApplied', status='stun', lasting=True)]))

    write_effect(k, F.effect(fx_id(k, 'storm'), 'Dust veil',
        'A whirling sandstorm round him: veils of dust, a turning vortex and stinging grit.', 80, [
        F.swirl('vortex', [0.55, 0.45, 0.32], 14.0, 2.0, speed=-140, y=0.6, a=0.55, tex='swirl-blur', sustain=True),
        F.layer('veil', 'Dust veil', F.stream(26, (1.0, 1.6), ends='effect', fade=0.8),
                F.shape('ring', 0.8, 5.0, 0.3, 2.0), F.launch('up', (0.5, 1.5)), F.orbit(-150, -90), F.physics(0.5, 0.4),
                F.size([(0, 0.4), (0.3, 1.0), (1, 1.2)], 4.0, 7.0), F.spin(0, 360, -60, 60), F.flip(first=6, last=63),
                F.colour([(0, TAN + [0]), (0.25, TAN + [0.42]), (1, F.mul(TAN, 0.8) + [0])]),
                F.board('fire-smoke', blend='alpha', soft=1.5)),
        F.layer('grit', 'Grit', F.stream(70, (0.4, 0.8), ends='effect', fade=0.4), F.shape('cylinder', 0.6, 5.5, 0.2, 3.0),
                F.launch('random', (1, 3)), F.orbit(-320, -200), F.size(F.BUMP, 0.12, 0.25, stretch=0.08),
                F.colour(F.soft([1.2, 1.0, 0.7], 0.2), 1.0, 2.0, shift=(0, 0, 0.6)), F.board('pin-dot', facing='velocity'))],
        layers=[F.sound('wind', 'asset.audio.combat.acid-4', 0.25, 0.3, 80, loop=True)], loop=True))
    write_ability(k, spell(k, a + 'dust-veil', 'self', ['ally'], 0, [
        status('veiled', 40, 'caster', 'positive', False, lifetime='instance',
               concealment={'fadeTicks': 0, 'breakOnAttack': False, 'breakOnCast': False}),
        damage(rp('damage'), query=around('caster', cells(450)))],
        params=dict(damage=[12, 22, 32, 42]), allow_self=True, prepare=0, recover=8,
        mana=[60, 70, 80, 90], cooldown=[40, 34, 28, 22],
        extra={'persistent': {'durationTicks': ticks(20), 'intervalTicks': 20, 'anchor': 'caster',
                              'endsWithCaster': True}},
        effects=[bind('storm', fx_id(k, 'storm'), 'statusApplied', status='veiled', lasting=True)]))

    write_effect(k, F.effect(fx_id(k, 'venom'), 'Venom', 'Magenta venom seeping from a poisoned unit.', 60, [
        F.layer('drips', 'Venom drips', F.stream(8, (0.5, 0.8), ends='effect', fade=0.3),
                F.shape('cylinder', 2.6, 0.8, 0, 1.4), F.launch('random', (0, 0.3)), F.physics(-8, 0.5),
                F.size(F.BUMP, 0.6, 0.9, stretch=0.04), F.colour(F.soft(F.MAGENTA, 0.2), 1.4, 2.4, shift=(0, 0.3, 1.0)),
                F.board('pin-dot', facing='velocity')),
        F.halo('ring', F.MAGENTA, 1.0, life=1.4, y=0.3, sz=(2.4, 3.4), bright=0.6)], loop=True))
    write_effect(k, F.effect(fx_id(k, 'venom-burst'), 'Venom burst',
        'The venom bursts: a magenta blast, a ring and spatters thrown wide.', 40, [
        F.flash('flash', F.MAGENTA, 7.0, y=1.6, life=0.3),
        F.ring('ring', F.MAGENTA, 0.5, 6.0, life=0.45, tex='ring-thick'),
        F.sparks('spatter', F.MAGENTA, 36, speed=(8, 15), life=(0.35, 0.7), y=1.2, gravity=-16, sz=0.6),
        F.smoke('cloud', [0.35, 0.1, 0.35], 0.4, 0, 0, burst_n=8, life=(0.7, 1.2), radius=1.6, y=0.8, sz=(2.0, 5.0))],
        layers=[F.sound('pop', 'asset.audio.combat.acid-1', 0.6, 0.9, 30), F.light('light', '#d45cff', 8, 1.5, 5.0, 12)]))
    write_ability(k, passive(k, a + 'venom-burst',
        params=dict(burst=[90, 130, 170, 210], fizzle=[32, 46, 60, 74]),
        extra={'combatModifiers': {'attackBonus': {'amount': 0, 'manaCost': 0, 'weapon': 'any', 'status': 'venom'}},
               'statuses': [status('venom', ticks(5))],
               'triggers': [
                   {'id': 'burst', 'event': 'death', 'whileStatus': 'venom', 'executor': 'statusSource', 'operations': [
                       damage(rp('burst'), query=around('point', cells(400))),
                       status('sapped', ticks(3), query=around('point', cells(400)),
                              modifiers={'moveSpeedPermille': -200})]},
                   {'id': 'fizzle', 'event': 'expired', 'whileStatus': 'venom', 'executor': 'statusSource',
                    'operations': [damage(rp('fizzle'), query=around('point', cells(400))),
                                   status('sapped', ticks(3), query=around('point', cells(400)),
                                          modifiers={'moveSpeedPermille': -200})]}]},
        effects=[bind('venom', fx_id(k, 'venom'), 'statusApplied', status='venom', lasting=True),
                 bind('burst', fx_id(k, 'venom-burst'), 'death')]))

    # Night pass (2026-11-23): the 2 s gather was a pale wispy ring on the night ground. Now the pit
    # darkens hard, a sand-lit rim marks the quake's reach (9) and tightens, sand and grit pour inward.
    write_effect(k, F.effect(fx_id(k, 'quake-gather'), 'Pit quake gathers',
        'Sand drawn in round him and the ground darkening into a pit as he stamps.', 80, [
        F.shade('pit', 20.0, 2.0, 0.7),
        F.layer('rim', 'Reach', F.stream(1.5, (1.0, 1.0), 1.6), F.shape('point', 0.4),
                F.size([(0, 1.0), (1, 0.85)], 18.0), F.spin(0, 360, 20, 40),
                F.colour(F.late(SANDLIGHT, 0.6), 0.7, 0.9, shift=(0, 0.3, 1.2)),
                F.board('ring-thick', facing='ground', soft=0.5)),
        F.implode('in', SANDLIGHT, 11.0, 1.5, life=0.9, rate=2.5, dur=1.8, shift=1.0, tex='ring-wispy'),
        F.layer('drawn', 'Drawn sand', F.stream(50, (0.8, 1.1), 1.9), F.shape('ring', 0.5, 11.0, 0.7, 0.3),
                F.launch('outward', (-12, -9)), F.physics(1.0, 0.5), F.orbit(60, 120),
                F.size([(0, 1.0), (1, 0.4)], 2.5, 4.0), F.spin(), F.flip(first=12, last=63),
                F.colour([(0, TAN + [0]), (0.3, TAN + [0.8]), (1, TAN + [0])]),
                F.board('fire-smoke', blend='alpha', soft=1.0)),
        F.layer('grit', 'Drawn grit', F.stream(60, (0.5, 0.8), 1.9), F.shape('ring', 0.6, 10.0, 0.6, 0.3),
                F.launch('outward', (-16, -12)), F.physics(0.0, 0.3), F.orbit(80, 160),
                F.size(F.SPARK, 0.4, 0.7, stretch=0.05), F.colour(F.late(SANDLIGHT, 0.6), 1.0, 2.5, shift=(0, 0.3, 1.6)),
                F.board('pin-dot', facing='velocity')),
        F.decal('cracks', 'swirl-blur', 16.0, 2.0, F.mul(SANDLIGHT, 0.35), 0.7, spin_speed=30)],
        layers=[F.sound('rumble', 'asset.audio.combat.building-collapse-2', 0.5, 0.6, 80)]))
    write_effect(k, F.effect(fx_id(k, 'quake-pulse'), 'Pit quake pulse',
        'A heavy sand shockwave rolls out of the pit: a dust wall, thrown rocks and a dark crater.', 40, [
        F.shade('pit', 20.0, 1.0, 0.45),
        F.ring('shock', [1.0, 0.8, 0.5], 1.0, 9.0, life=0.45, tex='ring-wispy', shift=0.3, bright=0.35),
        F.layer('wall', 'Dust wall', F.burst(36, (0.6, 1.0)), F.shape('ring', 0.3, 2.0, 0.8, 0.3),
                F.launch('outward', (16, 24)), F.physics(2.0, 2.4), F.size([(0, 0.4), (1, 1.0)], 3.0, 6.0),
                F.spin(0, 360, -40, 40), F.flip(first=8, last=63),
                F.colour([(0, TAN + [0]), (0.12, TAN + [0.7]), (1, F.mul(TAN, 0.8) + [0])]),
                F.board('fire-smoke', blend='alpha', soft=1.2)),
        F.debris('rocks', ROCK, 18, radius=3.0, speed=(9, 16), life=(0.8, 1.3), sz=(0.4, 1.0)),
        F.sparks('glints', [1.4, 1.0, 0.6], 24, speed=(10, 18), life=(0.3, 0.6), y=0.5, kind='ring', radius=2.0,
                 gravity=-10, shift=1.5)],
        layers=[F.sound('thud', 'asset.audio.combat.blunt-1', 0.7, 0.55, 30)]))
    write_effect(k, F.effect(fx_id(k, 'quake-release'), 'Pit quake erupts',
        'The pit erupts: a huge sand blast, columns of dust and rocks hurled high.', 70, [
        F.flash('flash', [1.4, 1.1, 0.7], 10.0, y=1.0, life=0.3, shift=0.6, bright=0.6),
        F.ring('shock', [1.0, 0.8, 0.5], 1.0, 12.0, life=0.55, tex='ring-wispy', shift=0.4, bright=0.45),
        F.layer('columns', 'Sand columns', F.burst(28, (0.9, 1.4)), F.shape('disc', 0.3, 8.0, 0.2),
                F.launch('up', (12, 22)), F.physics(-10, 1.2), F.size([(0, 0.4), (0.3, 1.0), (1, 1.4)], 2.5, 5.0),
                F.spin(0, 360, -50, 50), F.flip(first=6, last=63),
                F.colour([(0, TAN + [0]), (0.1, TAN + [0.75]), (1, F.mul(TAN, 0.8) + [0])]),
                F.board('fire-smoke', blend='alpha', soft=1.5)),
        F.debris('rocks', ROCK, 26, radius=4.0, speed=(12, 20), life=(1.0, 1.6), sz=(0.5, 1.2), angle=40)],
        layers=[F.sound('boom', 'asset.audio.combat.building-collapse-3', 0.8, 0.7, 60),
                F.light('light', '#ffd29a', 16, 2.0, 5.0, 20)]))
    write_ability(k, spell(k, a + 'pit-quake', 'self', ['ally'], 0, [
        damage(rp('pulse'), query=around('caster', cells(600))),
        status('quaked', ticks(2), query=around('caster', cells(600)),
               modifiers={'moveSpeedPermille': -300, 'attackSpeedPermille': -300})],
        params=dict(pulse=[70, 100, 130], quake=[120, 160, 200]), allow_self=True, prepare=80, recover=12,
        mana=[150, 225, 300], cooldown=[120, 110, 100], animations=('stomp', 'stomp', 'stomp'),
        extra={'persistent': {'durationTicks': rp('quake'), 'intervalTicks': 20, 'anchor': 'caster',
                              'endsWithCaster': True}},
        effects=[bind('gather', fx_id(k, 'quake-gather'), 'accepted', 'caster'),
                 bind('erupt', fx_id(k, 'quake-release'), 'released', 'caster'),
                 bind('pulse', fx_id(k, 'quake-pulse'), 'wave', 'caster'),
                 bind('hit', fx_id(k, 'lunge-hit'), 'damaged')]))

    TEXT[k] = {'name': 'Dunelord', 'description': 'Initiator. Bursts from the sand, hides in storms, shakes the earth.',
               'sand-lunge': ('Sand Lunge', 'Burrows forward, stunning all in its path.'),
               'dust-veil': ('Dust Veil', 'A sandstorm hides him and hurts enemies inside.'),
               'venom-burst': ('Venom Burst', 'His attacks poison. The poisoned burst when it ends.'),
               'pit-quake': ('Pit Quake', 'After a short channel, sand pulses hit and slow around him.')}
    icon(k, 'sand-lunge', 'ability', 'Sand Lunge',
         'SAND LUNGE: a huge antlion pincer bursting up out of sand on a diagonal, a spray of sand and pebbles '
         'thrown up around it. Only the pincer and the sand.')
    icon(k, 'dust-veil', 'ability', 'Dust Veil',
         'DUST VEIL: a whirling funnel of pale tan sand and grit, a spiral of dust round an empty eye. Only the '
         'sandstorm.')
    icon(k, 'venom-burst', 'passive', 'Venom Burst',
         'VENOM BURST: a round antlion venom gland swollen with glowing magenta venom, cracks of light about to '
         'burst, front on and symmetric. Only the gland.')
    icon(k, 'pit-quake', 'ability', 'Pit Quake',
         'PIT QUAKE: a dark sand pit seen from above with rings of cracked earth heaving outward, rocks lifting '
         'off the rim. Only the pit and its rings.')
    return {'body': 'unit.ants.marshal', 'base': [34, 0], 'speed': 8.0, 'modelScale': 4.5,
            'combat': {'attack': {'windupTicks': 21, 'recoveryTicks': 14, 'rangeBuffer': 0.3}},
            'attributes': {'primary': 'str', 'str': [22, 2.9], 'agi': [19, 1.8], 'int': [18, 1.8]},
            'abilities': [a + 'sand-lunge', a + 'dust-veil', a + 'venom-burst', a + 'pit-quake'],
            'ai': {a + 'sand-lunge': {'preference': 'enemy', 'intervalTicks': 20},
                   a + 'dust-veil': {'preference': 'enemy', 'intervalTicks': 40, 'threatRadius': 6},
                   a + 'venom-burst': {'preference': 'enemy', 'intervalTicks': 40},
                   a + 'pit-quake': {'preference': 'enemy', 'intervalTicks': 40, 'threatRadius': 7}},
            'presentation': {}}


# =======================================================================================
# Pebblehide (Tiny)
# =======================================================================================

def pebblehide():
    k = 'pebblehide'
    a = 'ability.lanes.pebblehide.'
    stun = stunned(k)

    # Night pass (2026-11-23): the boulders were 1.2–2 m grey sprites and the dust pale; weak at the
    # game camera. Now big tumbling boulders with dark shadows racing in under them, each landing in a
    # warm flash, tan dust, chips and sparks; a cracked dark footprint and a sand-lit rim hold the area.
    write_effect(k, F.effect(fx_id(k, 'rockslide'), 'Rockslide',
        'Boulders crash down on the area, throwing dust and splinters of stone.', 70, [
        F.shade('under', 12.0, 1.8, 0.55),
        F.decal('cracks', 'ground-scorch', 10.0, 1.8, [0.16, 0.11, 0.07], 0.75, blend='alpha', fout=0.75),
        F.layer('boulders', 'Falling boulders', F.stream(16, (0.45, 0.55), 0.9), F.shape('disc', 14.0, 4.0),
                F.launch('axis', (22, 28), axis=[0.0, -1.0, 0.0]), F.physics(-30, 0.0), F.bounce(0.2, 0.8, die=True),
                F.emit('death', (1, 1)), F.size(F.FLAT, 2.6, 3.8), F.spin(0, 360, -300, 300),
                F.flip(2, 2, 0, 3, 'random'), F.colour([(0, BOULDER + [1]), (1, BOULDER + [1])], 0.9, 1.2),
                F.board(F.VFX + 'chunk', blend='alpha')),
        F.layer('flash', 'Landing flash', F.on('boulders', 'hit', (0.25, 0.3)), F.shape('point', 0.4),
                F.size(F.POP, 3.5, 4.5), F.spin(), F.colour(F.hot(SANDLIGHT, 0.1, 0.4), 0.8, 1.2, shift=(0, 0.3, 1.6)),
                F.board('soft-disc', facing='ground', soft=0.4)),
        F.layer('impact', 'Impact dust', F.on('boulders', 'hit', (0.6, 1.0)), F.launch('outward', (2, 5)),
                F.physics(1.0, 2.0), F.size([(0, 0.4), (1, 1.0)], 3.5, 5.5), F.spin(), F.flip(first=8, last=63),
                F.colour([(0, TAN + [0]), (0.1, TAN + [0.85]), (1, TAN + [0])]),
                F.board('fire-smoke', blend='alpha', soft=0.8)),
        F.layer('chips', 'Stone chips', F.on('boulders', 'hit', (0.5, 0.8), spray=0.05, rate=80),
                F.launch('cone', (6, 11), 60), F.physics(-25, 0.3), F.size(F.FLAT, 0.6, 1.0), F.spin(0, 360, -800, 800),
                F.flip(2, 2, 0, 3, 'random'), F.colour([(0, ROCK + [1]), (0.85, ROCK + [1]), (1, ROCK + [0])]),
                F.board(F.VFX + 'chunk', blend='alpha')),
        F.layer('sparks', 'Sparks', F.on('boulders', 'hit', (0.25, 0.5), spray=0.05, rate=120),
                F.launch('cone', (6, 12), 70), F.physics(-12, 1.0), F.size(F.SPARK, 0.5, 0.7, stretch=0.05),
                F.colour(F.hot(SANDLIGHT, 0.06), 1.0, 3.0, shift=(0, 0.25, 2.0)), F.board('pin-dot', facing='velocity')),
        F.ring('rim', SANDLIGHT, 4.6, 5.2, life=1.6, tex='ring-wispy', shift=0.6, bright=0.5,
               curve=[(0, 0.8), (0.15, 1.0), (1, 1.0)])],
        layers=[F.sound('crash', 'asset.audio.combat.blunt-3', 0.7, 0.6, 30, start=14),
                F.sound('crash2', 'asset.audio.combat.building-collapse-4', 0.5, 1.2, 40, start=20)]))
    write_ability(k, spell(k, a + 'rockslide', 'point', ['enemy'], cells(600), [
        damage(rp('hit')), status('stun', 24, stun=True)],
        params=dict(hit=[20, 36, 52, 68]), radius=5, prepare=20, recover=12, mana=[100, 115, 130, 145],
        cooldown=[26, 22, 18, 14], visible=False, animations=('slam', 'slam', 'slam'),
        extra={'persistent': {'durationTicks': 50, 'intervalTicks': 10, 'anchor': 'point', 'endsWithCaster': False}},
        effects=[bind('slide', fx_id(k, 'rockslide'), 'released'),
                 bind('stun', stun, 'statusApplied', status='stun', lasting=True)]))

    # Night pass (2026-11-23): pale dust only, and the flung trail's layer stayed where the throw began
    # (follow off), so the flight drew nothing. The trail now rides the thrown unit (tan dust and a
    # pale streak), the grab heaves dust and grit, and the landing is a crater with a sand-lit ring.
    write_effect(k, F.effect(fx_id(k, 'fling-grab'), 'Fling grab', 'Dust kicked up as he heaves a unit overhead.', 36, [
        F.dust('dust', TAN, 0.85, 16, radius=1.8, speed=(6, 11), sz=(2.2, 4.5)),
        F.ring('ring', SANDLIGHT, 0.6, 5.0, life=0.4, tex='ring-wispy', shift=0.8, bright=0.6),
        F.sparks('grit', SANDLIGHT, 18, speed=(5, 10), life=(0.3, 0.6), y=1.0, gravity=-14, shift=1.6,
                 direction='cone', angle=40, kind='disc', radius=1.5)],
        layers=[F.sound('heave', 'asset.audio.combat.blunt-4', 0.5, 0.7, 20)]))
    write_effect(k, F.effect(fx_id(k, 'flung'), 'Flung', 'A dust trail behind a flung unit.', 60, [
        F.layer('trail', 'Dust trail', F.stream(40, (0.6, 1.0)), F.shape('sphere', 1.5, 1.0),
                F.launch('random', (0.2, 0.8)), F.size([(0, 0.4), (1, 1.0)], 2.0, 3.6), F.spin(),
                F.flip(first=10, last=63), F.colour([(0, TAN + [0]), (0.15, TAN + [0.85]), (1, TAN + [0])]),
                F.board('fire-smoke', blend='alpha', soft=0.5)),
        F.layer('streak', 'Streak', F.stream(60, (0.3, 0.3)), F.shape('point', 2.0),
                F.size([(0, 1.0), (1, 0.2)], 1.6),
                F.colour([(0, SANDLIGHT + [0.8]), (0.5, F.mul(SANDLIGHT, 0.6) + [0.5]), (1, [0, 0, 0, 0])],
                         shift=(0, 0.2, 0.8)),
                F.ribbon(F.VFX + 'wake', tiling=2.0))], loop=True))
    write_effect(k, F.delayed(F.effect(fx_id(k, 'fling-land'), 'Fling landing',
        'The flung unit slams down: a crater of dust, stone chips and a shock ring.', 50, [
        F.shade('under', 8.0, 1.4, 0.5),
        F.flash('flash', SANDLIGHT, 6.0, y=1.0, life=0.25, shift=1.2, bright=0.9),
        F.ring('shock', SANDLIGHT, 0.6, 6.5, life=0.45, tex='ring-thick', shift=1.2, bright=0.8),
        F.dust('dust', TAN, 0.85, 22, radius=1.5, speed=(10, 17), sz=(2.5, 5.5)),
        F.debris('chips', ROCK, 18, radius=1.2, speed=(8, 13), sz=(0.5, 1.0)),
        F.sparks('grit', SANDLIGHT, 20, speed=(8, 14), life=(0.3, 0.6), y=0.6, gravity=-14, shift=1.6),
        F.decal('crater', 'ground-scorch', 7.0, 2.0, [0.16, 0.11, 0.07], 0.75, blend='alpha')],
        layers=[F.sound('thud', 'asset.audio.combat.blunt-1', 0.8, 0.7, 30)]), 50))
    near = around('caster', cells(275), ['enemy', 'ally'], max_targets=1, excludePrimary=True)
    write_ability(k, spell(k, a + 'fling', 'unit', ['enemy', 'ally'], [12, 13, 14, 15], [
        # Nothing to throw: the cast gives its mana and cooldown back.
        {'op': 'branch', 'condition': {'kind': 'count', 'query': near, 'comparison': 'gte', 'value': 1},
         'then': [status('flung', 52, query=near, dispel=False),
                  {'op': 'pull', 'target': 'target', 'query': near, 'amount': 1600, 'toward': 'target',
                   'minDistance': 1.5, 'durationTicks': 52}],
         'else': [{'op': 'cooldown', 'target': 'caster', 'amount': 144000, 'scope': 'ability'},
                  {'op': 'mana', 'target': 'caster', 'amount': rp('mana')}]}],
        params=dict(damage=[75, 150, 225, 300]), prepare=20, recover=12, mana=[90, 100, 110, 120],
        cooldown=[20, 17, 14, 11], animations=('throw', 'throw', 'throw'),
        # It lands as the throw ends, hurting every enemy where it falls (itself, if an enemy).
        extra={'triggers': [{'id': 'land', 'event': 'expired', 'whileStatus': 'flung', 'executor': 'statusSource',
                             'operations': [damage(rp('damage'), query=around('point', cells(275)))]}]},
        effects=[bind('grab', fx_id(k, 'fling-grab'), 'released', 'caster'),
                 bind('flung', fx_id(k, 'flung'), 'statusApplied', status='flung', lasting=True),
                 bind('land', fx_id(k, 'fling-land'), 'statusApplied', status='flung')]))

    # Night pass (2026-11-23): the log never showed: turned (0, 90, 90) in the hand bone's frame it stood
    # on end inside his fist, a dark dot from above. It now runs across the fist as a club is gripped, is
    # bigger, lands with a heave of dust and bark as he grabs it, and a warm ring marks the held log;
    # each cleave throws a sand-lit arc of splinters and dust.
    log_mesh = F.mesh('log', 'asset.models.environment.woodland-drift-log', 80, socket='socket_hand_r', sz=0.6,
                      rotation=(0, 0, 0))
    write_effect(k, F.effect(fx_id(k, 'log'), 'Log swing', 'A heavy log in his fist, bark crumbs falling off it.', 80, [
        F.layer('crumbs', 'Bark crumbs', F.stream(6, (0.6, 1.0)), F.shape('sphere', 3.5, 1.4),
                F.physics(-12, 0.2), F.size(F.FLAT, 0.4, 0.6), F.spin(0, 360, -400, 400), F.flip(2, 2, 0, 3, 'random'),
                F.colour([(0, [0.36, 0.24, 0.14, 1]), (0.8, [0.36, 0.24, 0.14, 1]), (1, [0.36, 0.24, 0.14, 0])]),
                F.board(F.VFX + 'chunk', blend='alpha')),
        F.halo('held', SANDLIGHT, 0.9, life=1.6, y=0.3, sz=(4.2, 5.2), bright=0.45)],
        layers=[log_mesh], loop=True))
    write_effect(k, F.effect(fx_id(k, 'log-grab'), 'Log grab', 'He wrenches up a log: bark, dust and a heave.', 36, [
        F.dust('dust', TAN, 0.85, 16, radius=1.6, speed=(6, 11), sz=(2.2, 4.5)),
        F.ring('ring', SANDLIGHT, 0.6, 5.5, life=0.45, tex='ring-thick', shift=1.0, bright=0.7),
        F.debris('bark', [0.36, 0.24, 0.14], 16, radius=1.0, speed=(7, 12), sz=(0.4, 0.8)),
        F.sparks('grit', SANDLIGHT, 16, speed=(6, 11), life=(0.3, 0.6), y=1.5, gravity=-14, shift=1.6)],
        layers=[F.sound('heave', 'asset.audio.combat.blunt-4', 0.5, 0.6, 20)]))
    write_effect(k, F.effect(fx_id(k, 'log-hit'), 'Log hit', 'Splinters and dust where the log lands.', 30, [
        F.flash('flash', SANDLIGHT, 4.0, y=1.5, life=0.2, shift=1.2, bright=0.8),
        F.ring('arc', SANDLIGHT, 0.6, 4.5, life=0.3, tex='ring-wispy', shift=1.0, bright=0.6),
        F.debris('splinters', [0.36, 0.24, 0.14], 14, radius=0.6, speed=(7, 12), life=(0.6, 1.0), sz=(0.4, 0.7)),
        F.dust('dust', TAN, 0.75, 10, radius=1.0, speed=(5, 9), sz=(2.0, 3.5))],
        layers=[F.sound('thwack', 'asset.audio.combat.blunt-2', 0.6, 0.7, 20)]))
    log_profile()
    write_ability(k, spell(k, a + 'log-swing', 'self', ['ally'], 0, [
        status('log', ticks(15), 'caster', 'positive', False,
               form={'combatProfile': 'unit.lanes.pebblehide-log', 'scale': 1.0},
               rankedModifiers={'damagePermille': rp('bonus')},
               combatModifiers={'cleave': {'damagePermille': rp('splash'), 'radius': 5, 'arcDegrees': 120,
                                           'maxTargets': 8}})],
        params=dict(bonus=[150, 200, 250, 300], splash=[400, 600, 800, 1000]), allow_self=True, prepare=10,
        recover=10, mana=[40] * 4, cooldown=[16, 14, 12, 10],
        extra={'triggers': [{'id': 'worn', 'event': 'weaponHit', 'whileStatus': 'log', 'every': 5, 'operations': [
            {'op': 'removeStatus', 'target': 'caster', 'amount': 1, 'statuses': ['log']}]}]},
        effects=[bind('grab', fx_id(k, 'log-grab'), 'statusApplied', status='log'),
                 bind('log', fx_id(k, 'log'), 'statusApplied', status='log', lasting=True),
                 bind('cleave', fx_id(k, 'log-hit'), 'cleaved')]))

    write_effect(k, F.effect(fx_id(k, 'swell'), 'Swell', 'Stone plates grind and swell: a dusty heave and rising grit.', 50, [
        F.ring('shock', [1.0, 0.85, 0.6], 0.6, 5.0, life=0.5, tex='ring-wispy', shift=0.3, bright=0.3),
        F.dust('dust', TAN, 0.55, 14, radius=1.8, speed=(6, 11), sz=(2.0, 4.5)),
        F.motes('grit', [1.3, 1.15, 0.9], 0, burst_n=24, life=(0.8, 1.3), radius=2.0, height=4.0, y=0.5,
                speed=(2, 5), gravity=1.0, sz=(0.3, 0.7), tex='pin-dot')],
        layers=[F.sound('grind', 'asset.audio.combat.building-collapse-1', 0.5, 0.8, 40)]))
    write_ability(k, passive(k, a + 'swell', params=dict(damage=[50, 100, 150], armor=[6, 10, 14],
                                                         slower=[-200, -250, -300]),
        extra={'innate': [status('swollen', 0, 'caster', 'positive', False, lifetime='untilDeath',
                                 form={'scale': 1.25},
                                 rankedModifiers={'damage': rp('damage'), 'armor': rp('armor'),
                                                  'attackSpeedPermille': rp('slower')})]},
        effects=[bind('grow', fx_id(k, 'swell'), 'statusApplied', status='swollen')]))

    TEXT[k] = {'name': 'Pebblehide', 'description': 'Brute. Drops rocks, hurls foes, swings logs, grows huge.',
               'rockslide': ('Rockslide', 'Rocks crash down on an area, stunning.'),
               'fling': ('Fling', 'Throws the nearest unit at a target.'),
               'log-swing': ('Log Swing', 'Grabs a log: attacks reach further and splash. Lasts five swings.'),
               'swell': ('Swell', 'Grows larger: more damage and armour, slower attacks.'),
               'units': {'unit.lanes.pebblehide-log.name': 'Log',
                         'unit.lanes.pebblehide-log.description': 'A heavy log.'}}
    icon(k, 'rockslide', 'ability', 'Rockslide',
         'ROCKSLIDE: three heavy grey boulders tumbling down on a diagonal, chips of stone and dust breaking off '
         'them. Only the boulders.')
    icon(k, 'fling', 'ability', 'Fling',
         'FLING: a huge stony fist with rock plates hurling a small round pebble off its fingertips on an upward '
         'diagonal, a dust arc behind it. Only the fist and the pebble.')
    icon(k, 'log-swing', 'ability', 'Log Swing',
         'LOG SWING: a thick mossy log gripped in a stony fist, swung on a diagonal, bark splinters flying off '
         'its end. Only the fist and the log.')
    icon(k, 'swell', 'passive', 'Swell',
         'SWELL: a massive round stone pill-bug shell plate front on, cracks glowing faint warm white as it '
         'swells, symmetric. Only the plate.')
    return {'body': 'unit.ants.marshal', 'base': [22, 0], 'speed': 8.1, 'modelScale': 4.5,
            'combat': {'attack': {'windupTicks': 20, 'recoveryTicks': 14, 'rangeBuffer': 0.3}},
            'attributes': {'primary': 'str', 'str': [30, 3.8], 'agi': [9, 0.9], 'int': [17, 2.2]},
            'abilities': [a + 'rockslide', a + 'fling', a + 'log-swing', a + 'swell'],
            'ai': {a + 'rockslide': {'preference': 'enemy', 'intervalTicks': 20},
                   a + 'fling': {'preference': 'enemy', 'intervalTicks': 30},
                   a + 'log-swing': {'preference': 'enemy', 'intervalTicks': 30, 'threatRadius': 6},
                   a + 'swell': {'preference': 'enemy', 'intervalTicks': 40}},
            'presentation': {}}


def log_profile():
    """The weapon Pebblehide swings while he holds a log: the same blow, longer reach."""
    OUT['units/summons/pebblehide-log.json'] = {
        'id': 'unit.lanes.pebblehide-log', 'model': 'asset.models.environment.woodland-drift-log',
        'icon': 'asset.portraits.units.lanes-pebblehide', 'creation': None,
        'body': {'maxHp': 100, 'armor': 0, 'armorType': 'light'}, 'vision': 2, 'behaviorSets': [],
        'behaviors': {'combat': {'damage': 22, 'damageType': 'hero', 'range': 2.5, 'cooldownTicks': 68,
                                 'aggroRange': 10, 'attack': {'windupTicks': 20, 'recoveryTicks': 14,
                                                              'rangeBuffer': 0.3}}},
        'level': 1, 'supplyCost': 0, 'bounty': [], 'selectable': False,
        'dimensions': {'radius': 1.2, 'height': 4.0, 'formationSpacing': 2.0}}


# =======================================================================================
# Mourncap (Necrophos)
# =======================================================================================

def mourncap():
    k = 'mourncap'
    a = 'ability.lanes.mourncap.'

    write_effect(k, F.effect(fx_id(k, 'pulse'), 'Rot pulse',
        'A violet pulse of rot rolls out from him: a wave ring, spores thrown wide and a dark heart.', 50, [
        F.shade('under', 14.0, 0.9, 0.4),
        F.flash('flash', F.MAGENTA, 7.0, y=2.0, life=0.3),
        F.ring('wave', F.VIOLET, 0.8, 7.0, life=0.55, tex='ring-thick', shift=2.5,
               curve=[(0, 0.1), (0.6, 0.9), (1, 1.0)]),
        F.ring('smear', F.MAGENTA, 0.8, 6.5, life=0.4, rate=24, dur=0.4, bright=0.4, tex='ring-wispy'),
        F.layer('spores', 'Spores', F.burst(60, (0.5, 0.9)), F.shape('ring', 1.5, 1.0, 0.6, 1.0),
                F.launch('outward', (10, 15)), F.physics(1.0, 1.8), F.turbulence(3.0, 1.5, 1.0),
                F.size(F.BUMP, 0.4, 0.9), F.colour(F.hot(F.MAGENTA, 0.1, 0.5), 1.0, 3.0, shift=(0, 0.2, 1.5)),
                F.board('star-glint'))],
        layers=[F.sound('pulse', 'asset.audio.combat.magic-1', 0.7, 0.6, 30), F.light('light', '#c45cff', 10, 2.0, 5.0, 14)]))
    write_effect(k, F.effect(fx_id(k, 'rot-hit'), 'Rot hit', 'A violet burst of rot on an enemy.', 24, [
        F.flash('flash', F.MAGENTA, 3.0, y=2.0, life=0.2),
        F.sparks('spores', F.VIOLET, 12, speed=(3, 6), life=(0.25, 0.5), y=2.0, gravity=-2)]))
    write_effect(k, F.effect(fx_id(k, 'rot-mend'), 'Rot mend', 'Gold and violet motes lifting off a mended ally.', 40, [
        F.orb('glow', F.GOLD, 3.0, y=2.2, life=0.5, bright=0.6),
        F.spiral('glints', F.GOLD, 40, 0.3, radius=1.2, life=(0.5, 0.9), sz=(0.4, 0.9), height=1.5)]))
    write_ability(k, spell(k, a + 'rot-pulse', 'self', ['ally'], 0, [
        damage(rp('damage'), query=around('caster', cells(500))),
        {'op': 'heal', 'target': 'target', 'query': around('caster', cells(500), ['ally'], True),
         'amount': rp('heal')}],
        params=dict(damage=[80, 120, 160, 200], heal=[60, 80, 100, 120]), allow_self=True, prepare=10, recover=12,
        mana=[100, 120, 140, 160], cooldown=[8, 7, 6, 5], animations=('pulse', 'pulse', 'pulse'),
        effects=[bind('pulse', fx_id(k, 'pulse'), 'released', 'caster'),
                 bind('hit', fx_id(k, 'rot-hit'), 'damaged'),
                 bind('mend', fx_id(k, 'rot-mend'), 'healed')]))

    write_effect(k, F.effect(fx_id(k, 'shroud'), 'Spore shroud',
        'He turns ghostly: a pale violet haze of spores wrapped round him, wisps rising off it.', 80, [
        F.layer('haze', 'Haze', F.stream(10, (0.9, 1.3), ends='effect', fade=0.5), F.shape('cylinder', 1.5, 1.4, 0.3, 3.0),
                F.launch('up', (0.4, 1.0)), F.turbulence(1.5, 1.5, 0.6), F.size([(0, 0.5), (1, 1.0)], 2.5, 4.0),
                F.spin(0, 360, -30, 30), F.flip(first=10, last=63),
                F.colour([(0, [0.42, 0.26, 0.85, 0]), (0.3, [0.42, 0.26, 0.85, 0.45]), (1, [0.3, 0.15, 0.7, 0])],
                         shift=(0, 0.3, 0.0)), F.board('fire-smoke', soft=1.0)),
        F.motes('wisps', [0.8, 0.65, 1.3], 14, life=(0.8, 1.4), radius=1.6, height=3.0, y=0.5, speed=(1, 2.5),
                gravity=1.5, sz=(0.3, 0.8), spin_orbit=(60, 140), ends='effect'),
        F.halo('ground', F.VIOLET, 0.8, life=2.0, y=0.3, sz=(5.0, 9.0), bright=0.35, ends='effect')],
        layers=[F.light('light', '#b49cff', 6, 2.0, 2.0, 80, sustain=True)], loop=True))
    write_effect(k, F.effect(fx_id(k, 'shrouded-slow'), 'Shroud chill', 'Faint violet motes on slowed enemies.', 40, [
        F.motes('motes', F.VIOLET, 5, life=(0.6, 1.0), radius=1.0, height=2.0, y=0.6, speed=(0.2, 0.6), gravity=-0.5,
                sz=(0.25, 0.5), tex='pin-dot', ends='effect', bright=(0.6, 1.5))], loop=True))
    write_ability(k, spell(k, a + 'spore-shroud', 'self', ['ally'], 0, [
        status('shroud', rp('duration'), 'caster', 'positive', True, ethereal=True,
               damageTakenPermille={'spell': 1200}, rankedModifiers={'healthRegenPerSecond': rp('regen')})],
        params=dict(duration=[120, 140, 160, 180], regen=[4, 6, 8, 10], slow=[-100, -150, -200, -250]),
        allow_self=True, prepare=10, recover=8, mana=[50] * 4, cooldown=[22, 20, 18, 16],
        extra={'triggers': [{'id': 'chill', 'event': 'interval', 'intervalTicks': 10, 'whileStatus': 'shroud',
                             'operations': [status('shrouded', 20, query=around('caster', cells(625)),
                                                   rankedModifiers={'moveSpeedPermille': rp('slow')})]}]},
        effects=[bind('shroud', fx_id(k, 'shroud'), 'statusApplied', status='shroud', lasting=True),
                 bind('slow', fx_id(k, 'shrouded-slow'), 'statusApplied', status='shrouded', lasting=True)]))

    write_effect(k, F.effect(fx_id(k, 'wither-tick'), 'Wither', 'A dark violet wisp drawn off a withering enemy.', 30, [
        F.layer('wisp', 'Wisp', F.burst(4, (0.5, 0.8)), F.shape('sphere', 2.4, 0.6), F.launch('up', (1.0, 2.0)),
                F.size(F.BUMP, 0.4, 0.7), F.colour(F.soft(F.DEEP_VIOLET, 0.2), 1.0, 2.0, shift=(0, 0.2, 1.0)),
                F.board('pin-dot'))]))
    write_effect(k, F.effect(fx_id(k, 'wither-aura'), 'Wither aura', 'A faint violet ring breathing round him.', 40, [
        F.ring('breath', F.DEEP_VIOLET, 11.0, 13.0, life=1.0, tex='ring-wispy', shift=0.2, bright=0.08,
               curve=INHALE_RING)]))
    write_ability(k, passive(k, a + 'wither-aura', params=dict(share=[8, 12, 16, 20]),
        extra={'triggers': [{'id': 'wither', 'event': 'interval', 'intervalTicks': 40, 'operations': [
            damage(0, query=around('caster', cells(900)),
                   scale={'source': 'recipient', 'stat': 'maxHealth', 'permille': rp('share')})]}]},
        effects=[bind('tick', fx_id(k, 'wither-tick'), 'damaged'),
                 bind('aura', fx_id(k, 'wither-aura'), 'interval', 'caster')]))

    write_effect(k, F.effect(fx_id(k, 'bloom-mark'), 'Last Bloom',
        'A dark bloom closes round the doomed: a turning violet sigil, petals drawn inward and a ghostly '
        'scythe-light gathering above.', 60, [
        F.shade('under', 12.0, 1.6, 0.65, sustain=True),
        F.decal('sigil', 'bloom-sigil', 10.0, 1.6, F.MAGENTA, 1.0, spin_speed=-70, shift=(0, 0.2, 1.2), sustain=True),
        F.swirl('swirl', F.DEEP_VIOLET, 7.0, 1.6, speed=160, sustain=True),
        F.layer('petals', 'Petals', F.stream(40, (0.6, 0.9), ends='effect', fade=0.3),
                F.shape('ring', 0.8, 6.0, 0.8, 0.3), F.launch('outward', (-8, -6)), F.orbit(120, 220),
                F.physics(5.0, 0.5), F.size([(0, 0.5), (0.5, 1.0), (1, 0.2)], 0.8, 1.5, stretch=0.06),
                F.colour(F.late(F.MAGENTA, 0.6), 1.0, 3.0, shift=(0, 0.2, 2.0)), F.board('soft-dot-tight',
                                                                                    facing='velocity')),
        F.layer('halo', 'Gathering light', F.stream(8, (0.5, 0.5), ends='effect', fade=0.3), F.shape('point', 6.0),
                F.size([(0, 1.0), (1, 0.2)], 7.0), F.colour(F.late(F.VIOLET, 0.8), 1.0, shift=(0, 0.2, 2.0)),
                F.spin(), F.board('ring-wispy')),
        F.column('drawn', F.DEEP_VIOLET, 20, 0, radius=2.2, speed=(4, 8), life=(0.5, 0.8), width=(0.6, 1.2),
                 gravity=8, inner=0.6, bright=(0.6, 1.2))],
        layers=[F.light('light', '#9a4cff', 10, 3.0, 4.0, 60, sustain=True),
                F.sound('toll', 'asset.audio.spells.frost-impact', 0.6, 0.45, 60)], loop=True))
    write_effect(k, F.effect(fx_id(k, 'bloom-reap'), 'Last Bloom reaps',
        'The scythe falls: a towering violet column, a black-violet flash, petals bursting out and a lasting '
        'dark bloom on the ground.', 90, [
        F.shade('under', 18.0, 2.2, 0.7),
        F.flash('flash', F.MAGENTA, 16.0, y=3.0, life=0.35, shift=1.8),
        F.flash('white', [1.4, 1.2, 1.6], 8.0, y=3.0, life=0.15, shift=2.0),
        F.layer('slash', 'Scythe stroke', F.burst(40, (0.25, 0.35)), F.shape('ring', 3.0, 3.5, 0.95, 0.0),
                F.launch('axis', (0, 0)), F.orbit(-900, -900), F.size([(0, 0.2), (0.15, 1.0), (1, 0.0)], 1.4, 2.4,
                                                                      stretch=0.0),
                F.colour(F.hot([1.2, 0.7, 1.6], 0.1), 2.0, shift=(0, 0.2, 2.5)), F.board('soft-dot-tight')),
        F.column('column', F.MAGENTA, 90, 0.5, radius=1.4, speed=(24, 38), life=(0.4, 0.8), width=(1.5, 3.0),
                 shift=2.0),
        F.column('rays', F.whiten(F.VIOLET, 0.3), 40, 0.4, radius=0.5, speed=(30, 45), life=(0.3, 0.5),
                 width=(0.5, 1.0), tex='soft-beam-thin', shift=1.4),
        F.ring('shock', F.MAGENTA, 1.0, 9.0, life=0.55, tex='ring-thick', shift=1.4),
        F.ring('smear', F.VIOLET, 1.0, 8.0, life=0.35, rate=30, dur=0.4, bright=0.5),
        F.layer('petals', 'Petals', F.burst(80, (0.8, 1.5)), F.shape('sphere', 2.5, 1.0, fill='surface'),
                F.launch('outward', (10, 20)), F.physics(-3.0, 1.6), F.turbulence(3.0, 1.5, 1.0),
                F.size([(0, 0.4), (0.1, 1.0), (1, 0.4)], 0.6, 1.4, stretch=0.05), F.spin(0, 360, -200, 200),
                F.colour(F.hot(F.MAGENTA, 0.08, 0.5), 1.0, 4.0, shift=(0, 0.25, 2.0)),
                F.board('soft-dot-tight', facing='velocity')),
        F.decal('bloom', 'bloom-sigil', 14.0, 2.2, F.DEEP_VIOLET, 0.9, spin_speed=20, shift=(0, 0.2, 1.0)),
        F.smoke('dark', [0.12, 0.04, 0.16], 0.55, 0, 0, burst_n=12, life=(1.0, 1.8), radius=2.5, y=1.0,
                sz=(3.0, 7.0), rise=(1.0, 2.5))],
        layers=[F.light('light', '#c05cff', 16, 3.0, 10.0, 24),
                F.sound('reap', 'asset.audio.combat.blade-3', 0.9, 0.55, 30),
                F.sound('boom', 'asset.audio.spells.frost-impact', 0.7, 0.4, 60)]))
    write_ability(k, spell(k, a + 'last-bloom', 'unit', ['enemy'], cells(600), [
        status('doomed', 60, stun=True, dispel=False)],
        params=dict(reap=[700, 800, 900]), prepare=20, recover=40, mana=[200, 350, 500], cooldown=[100, 85, 70],
        animations=('reap', 'reap', 'reap'),
        extra={'piercesSpellImmunity': True,
               'persistent': {'durationTicks': 61, 'intervalTicks': 60, 'anchor': 'target', 'endsWithCaster': False,
                              'pulse': [damage(0, scale={'source': 'recipient', 'stat': 'missingHealth',
                                                         'permille': rp('reap')})]}},
        effects=[bind('mark', fx_id(k, 'bloom-mark'), 'statusApplied', status='doomed', lasting=True),
                 bind('reap', fx_id(k, 'bloom-reap'), 'wave')]))

    TEXT[k] = {'name': 'Mourncap', 'description': 'Caster. Pulses rot, turns ghostly, withers all near, reaps the weak.',
               'rot-pulse': ('Rot Pulse', 'Hurts nearby enemies and heals nearby allies.'),
               'spore-shroud': ('Spore Shroud', 'Turns ghostly: immune to blows, heals faster, slows foes near.'),
               'wither-aura': ('Wither Aura', 'Nearby enemies wither by a share of their health each second.'),
               'last-bloom': ('Last Bloom', 'Stuns, then strikes harder the more health the target has lost.')}
    icon(k, 'rot-pulse', 'ability', 'Rot Pulse',
         'ROT PULSE: a round violet shock wave of rot bursting from a dark mushroom cap seen from above, spores '
         'flung out in a ring. Only the cap and the wave. Energy colour: violet.')
    icon(k, 'spore-shroud', 'ability', 'Spore Shroud',
         'SPORE SHROUD: a ghostly translucent pale-violet hooded mushroom cap dissolving into drifting spores. '
         'Only the ghostly cap. Energy colour: pale violet.')
    icon(k, 'wither-aura', 'passive', 'Wither Aura',
         'WITHER AURA: a withered leaf curling and crumbling to dark violet dust, front on and symmetric. Only '
         'the leaf.')
    icon(k, 'last-bloom', 'ability', 'Last Bloom',
         'LAST BLOOM: a curved bone scythe blade on a diagonal, a dark violet flower blooming open on its edge. '
         'Only the blade and the flower. Energy colour: violet.')
    return {'body': 'unit.ants.royal-alchemist', 'base': [24, 0], 'speed': 7.5, 'modelScale': 4.5,
            'combat': {'range': round(550 / R, 1), 'projectile': {'speed': round(900 / R)},
                       'attack': {'windupTicks': 16, 'recoveryTicks': 16, 'rangeBuffer': 0.375}},
            'attributes': {'primary': 'int', 'str': [18, 2.7], 'agi': [12, 1.3], 'int': [21, 3.3]},
            'abilities': [a + 'rot-pulse', a + 'spore-shroud', a + 'wither-aura', a + 'last-bloom'],
            'ai': {a + 'rot-pulse': {'preference': 'enemy', 'intervalTicks': 20},
                   a + 'spore-shroud': {'preference': 'enemy', 'intervalTicks': 30, 'threatRadius': 8},
                   a + 'wither-aura': {'preference': 'enemy', 'intervalTicks': 40},
                   a + 'last-bloom': {'preference': 'enemy', 'intervalTicks': 30}},
            'presentation': {'projectile': None, 'projectileSocket': 'socket_hand_r',
                             'launchEffect': 'effect.neutral.violet-sporeling-bolt',
                             'impactEffect': 'effect.neutral.violet-sporeling-burst'}}


INHALE_RING = [(0, 0.85), (0.5, 0.95), (1, 1.0)]

HEROES = [('hexbeetle', hexbeetle), ('frostweaver', frostweaver), ('quillback', quillback),
          ('dunelord', dunelord), ('pebblehide', pebblehide), ('mourncap', mourncap)]


def main():
    only = sys.argv[1:]
    kits = {}
    for key, make in HEROES:
        kits[key] = make()
    for path, doc in OUT.items():
        if only and not any(f'/{k}/' in path or f'/{k}-' in path or f'/{k}.' in path for k in only):
            continue
        full = os.path.join(PACKAGE, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, 'w') as f:
            f.write(json.dumps(doc, indent=2, ensure_ascii=False) + '\n')
    for key, kit in kits.items():
        if only and key not in only:
            continue
        t = TEXT[key]
        words = {f'unit.lanes.{key}.name': t['name'], f'unit.lanes.{key}.description': t['description']}
        words.update(t.get('units', {}))
        for ability in kit['abilities']:
            name, line = t[ability.split('.')[-1]]
            words[f'{ability}.name'] = name
            words[f'{ability}.description'] = line
        with open(os.path.join(PACKAGE, 'text', 'en', f'hero-{key}.json'), 'w') as f:
            f.write(json.dumps(words, indent=2, ensure_ascii=False) + '\n')
        with open(os.path.join(ROOT, 'tools', 'maps', 'dotf_heroes', f'{key}.json'), 'w') as f:
            f.write(json.dumps(kit, indent=2, ensure_ascii=False) + '\n')
    concept = '.asset-work/concepts/buildings/dotf-heroes/'
    refs = {'dotf-quillback-spined-back': ('quillback-front-2.png', 'Take the quills\' colours and shape only.'),
            'dotf-quillback-bristling-rage': ('quillback-front-2.png', 'Take the face, helmet and quills only.'),
            'dotf-dunelord-sand-lunge': ('dunelord-front-1.png', 'Take the pincer\'s shape and colour only.'),
            'dotf-hexbeetle-bone-ward': ('hexbeetle-front-1.png', 'Take the bone and skull colours only.')}
    for item in ICONS:
        if item['name'] in refs:
            item['refs'] = [concept + refs[item['name']][0]]
            item['refnote'] = refs[item['name']][1]
    spec = os.path.join(ROOT, 'tools', 'icons', 'specs', 'dotf-abilities-4.json')
    with open(spec, 'w') as f:
        f.write(json.dumps({'n': 2, 'items': ICONS}, indent=1, ensure_ascii=False) + '\n')
    print('wrote', len(OUT), 'files,', len(kits), 'kits,', len(ICONS), 'icons')


if __name__ == '__main__':
    main()
