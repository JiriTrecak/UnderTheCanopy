"""Forest heroes, set 3 (2026-11-22): Galedart, Moonleap, Duskreaper, Nullfang, Still Hour and
Twigshade for Defense of the Forest. Writes, into the map package, each hero's four abilities
(`abilities/heroes/<key>/`), their effects in the authoring nodes (D113/D115,
`effects/heroes/<key>/`), its words (`text/en/hero-<key>.json`), and its kit
(`tools/maps/dotf_heroes/<key>.json`, read by defense_of_the_forest.forest_heroes()).

Numbers are Dota 2 7.x's (D206), distances at 70 Dota units a world unit, 40 ticks a second;
the recipes are the engine's (D215). Effects follow skill canopy-effect-design, built from
tools/effects/showcase.py's node helpers; checked at night.

    python3 tools/maps/dotf_heroes_3.py
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, 'tools', 'effects'))
from showcase import layer, burst, stream, life, at, size, colour, board, ground, spin, TWINKLE  # noqa: E402

PACKAGE = os.path.join(ROOT, 'base', 'maps', 'skirmish', 'defense-of-the-forest.utcm')
KITS = os.path.join(HERE, 'dotf_heroes')
HEROES = ('galedart', 'moonleap', 'duskreaper', 'nullfang', 'still-hour', 'twigshade')


# ---------------------------------------------------------------------------------------
# Abilities

def R(name):
    return {'rankParameter': name}


def ranks(**params):
    n = len(next(iter(params.values())))
    return [{k: v[i] for k, v in params.items()} for i in range(n)]


def cast(prepare, recover, mana, cooldown, **more):
    return dict({'prepareTicks': prepare, 'recoverTicks': recover,
                 'cost': {'resource': 'mana', 'amount': mana, 'commit': 'release'},
                 'cooldown': {'ticks': cooldown, 'start': 'release', 'scope': 'ability'},
                 'cancelBeforeRelease': 'refund',
                 'revalidateAtRelease': ['caster', 'target', 'range', 'visibility', 'relationship']}, **more)


PASSIVE_CAST = cast(0, 0, 0, 0)


def unit_aim(relations, range_, **more):
    return dict({'kind': 'unit', 'relations': relations, 'allowSelf': False, 'alive': True, 'visible': True,
                 'range': range_, 'outOfRange': 'reject'}, **more)


def point_aim(range_, radius=None, relations=('enemy',), visible=True, **more):
    t = {'kind': 'point', 'relations': list(relations), 'allowSelf': False, 'alive': True, 'visible': visible,
         'range': range_, 'outOfRange': 'reject'}
    if radius is not None:
        t['radius'] = radius
    return dict(t, **more)


SELF = {'kind': 'self', 'relations': ['ally'], 'allowSelf': True, 'alive': True, 'visible': True,
        'range': 0, 'outOfRange': 'reject'}


def anims(state, channel=None):
    a = {'prepare': state, 'release': state, 'recover': state, 'fallback': 'idle'}
    if channel:
        a['channel'] = channel
    return a


def fx(key, name, event, anchor='target', **more):
    """An effect binding."""
    return dict({'id': (event + '-' + name)[:64], 'effect': f'effect.lanes.{key}.{name}', 'event': event,
                 'anchor': anchor}, **more)


def status(id, amount, polarity='negative', target='target', dispel=True, **more):
    return dict({'op': 'status', 'target': target, 'id': id, 'amount': amount, 'polarity': polarity,
                 'dispel': dispel}, **more)


def ability(key, akey, *, activation='targeted', ranks_, targeting, cast_, on_release, anim, effects,
            icon=True, **more):
    d = {'id': f'ability.lanes.{key}.{akey}', 'activation': activation, 'ranks': ranks_,
         'targeting': targeting, 'cast': cast_, 'onRelease': on_release}
    d.update(more)
    d['presentation'] = {'animations': anims(*anim) if isinstance(anim, tuple) else anims(anim),
                         'effects': effects}
    if icon:
        d['presentation'] = dict({'icon': f'asset.icons.defense-of-the-forest.{key}-{akey}'}, **d['presentation'])
    return d


def passive(key, akey, ranks_, **more):
    return ability(key, akey, activation='passive', ranks_=ranks_, targeting=SELF, cast_=PASSIVE_CAST,
                   on_release=more.pop('on_release', []), anim='idle', effects=more.pop('effects', []), **more)


# --- Galedart (Windranger) ------------------------------------------------------------
def galedart():
    k = 'galedart'
    behind = {'center': 'target', 'radius': 8, 'relations': ['enemy'], 'arcDegrees': 50, 'excludePrimary': True}
    snare = ability(
        k, 'snare-shot', ranks_=ranks(mana=[90, 100, 110, 120], cooldown=[560, 520, 480, 440],
                                      bind=[48, 72, 96, 120]),
        targeting=unit_aim(['enemy'], 11), cast_=cast(6, 10, R('mana'), R('cooldown')),
        delivery={'kind': 'projectile', 'speed': 24},
        on_release=[{'op': 'branch',
                     'condition': {'kind': 'count', 'query': behind, 'comparison': 'gte', 'value': 1},
                     'then': [status('shackled', R('bind'), stun=True),
                              status('tethered', R('bind'), stun=True,
                                     query=dict(behind, maxTargets=1))],
                     'else': [status('snared', 30, stun=True)]}],
        anim='attack',
        effects=[fx(k, 'snare-shot-cast', 'released', 'caster'),
                 fx(k, 'snare-shot-flight', 'projectile', durationFrom='delivery'),
                 fx(k, 'snare-shot-hit', 'impact'),
                 fx(k, 'snare-shot-bind', 'statusApplied', lifetime='status', statusId='shackled'),
                 dict(fx(k, 'snare-shot-bind', 'statusApplied', lifetime='status', statusId='tethered'),
                      id='statusApplied-snare-shot-bind-pair'),
                 dict(fx(k, 'snare-shot-bind', 'statusApplied', lifetime='status', statusId='snared'),
                      id='statusApplied-snare-shot-bind-short')])
    gust = ability(
        k, 'piercing-gust', ranks_=ranks(mana=[90, 100, 110, 120], cooldown=[480, 440, 400, 360],
                                         damage=[120, 200, 280, 360]),
        targeting=point_aim(37, visible=False), cast_=cast(40, 10, R('mana'), R('cooldown')),
        delivery={'kind': 'line', 'speed': 43, 'length': 37, 'width': 0.9, 'retentionPermille': 800},
        on_release=[{'op': 'damage', 'target': 'target', 'amount': R('damage'), 'damageType': 'spell'}],
        anim='shoot_charged',
        effects=[fx(k, 'piercing-gust-charge', 'accepted', 'caster'),
                 fx(k, 'piercing-gust-release', 'released', 'caster'),
                 fx(k, 'piercing-gust-flight', 'projectile', durationFrom='delivery'),
                 fx(k, 'piercing-gust-hit', 'damaged')])
    tailwind = ability(
        k, 'tailwind', ranks_=ranks(cooldown=[600, 560, 520, 480], duration=[120, 160, 200, 240]),
        targeting=SELF, cast_=cast(0, 4, 50, R('cooldown')),
        on_release=[status('windrun', R('duration'), 'positive', 'caster', False,
                           modifiers={'moveSpeedPermille': 600},
                           combatModifiers={'evasionPermille': 1000}),
                    status('buffeted', 100, modifiers={'moveSpeedPermille': -500},
                           query={'center': 'caster', 'radius': 4, 'relations': ['enemy']})],
        anim='cast',
        effects=[fx(k, 'tailwind-cast', 'released', 'caster'),
                 fx(k, 'tailwind-run', 'statusApplied', lifetime='status', statusId='windrun')])
    hail = ability(
        k, 'hail-of-darts', ranks_=ranks(mana=[75, 100, 125], cooldown=[2800, 2000, 1200],
                                         weaker=[-500, -400, -300]),
        targeting=unit_aim(['enemy'], 10), cast_=cast(6, 16, R('mana'), R('cooldown')),
        on_release=[status('focus', 800, 'positive', 'caster', False,
                           modifiers={'attackSpeedPermille': 1000},
                           rankedModifiers={'damagePermille': R('weaker')}),
                    status('marked', 800, dispel=False, modifiers={'armor': 0})],
        anim='shoot_rapid',
        effects=[fx(k, 'hail-of-darts-cast', 'released', 'caster'),
                 fx(k, 'hail-of-darts-focus', 'statusApplied', lifetime='status', statusId='focus'),
                 fx(k, 'hail-of-darts-mark', 'statusApplied', lifetime='status', statusId='marked')])
    return [snare, gust, tailwind, hail]


# --- Moonleap (Mirana) ----------------------------------------------------------------
def moonleap():
    k = 'moonleap'
    moonfall = ability(
        k, 'moonfall', ranks_=ranks(mana=[80, 100, 120, 140], cooldown=[480, 440, 400, 360],
                                    damage=[75, 150, 225, 300], second=[56, 112, 168, 225]),
        targeting=SELF, cast_=cast(12, 20, R('mana'), R('cooldown')),
        on_release=[{'op': 'damage', 'target': 'target', 'amount': R('damage'), 'damageType': 'spell',
                     'query': {'center': 'caster', 'radius': 9, 'relations': ['enemy']}},
                    {'op': 'damage', 'target': 'target', 'amount': R('second'), 'damageType': 'spell',
                     'query': {'center': 'caster', 'radius': 5, 'relations': ['enemy'], 'maxTargets': 1}}],
        anim='channel_sky',
        effects=[fx(k, 'moonfall-cast', 'released', 'caster'),
                 fx(k, 'moonfall-star', 'damaged')])
    arrow = ability(
        k, 'moon-arrow', ranks_=ranks(cooldown=[680, 640, 600, 560], damage=[50, 140, 230, 320]),
        targeting=point_aim(30, visible=False), cast_=cast(20, 10, 100, R('cooldown')),
        delivery={'kind': 'line', 'speed': 12, 'length': 30, 'width': 0.8, 'maxTargets': 1},
        on_release=[{'op': 'damage', 'target': 'target', 'amount': R('damage'), 'damageType': 'spell',
                     'scale': {'source': 'distance', 'permille': 6500}},
                    status('moonstruck', 20, stun=True, scale={'source': 'distance', 'permille': 7000})],
        anim='shoot_charged',
        effects=[fx(k, 'moon-arrow-cast', 'released', 'caster'),
                 fx(k, 'moon-arrow-flight', 'projectile', durationFrom='delivery'),
                 fx(k, 'moon-arrow-hit', 'impact'),
                 fx(k, 'moon-arrow-stun', 'statusApplied', lifetime='status', statusId='moonstruck')])
    leap = ability(
        k, 'leap', ranks_=ranks(cooldown=[800, 640, 480, 320], haste=[400, 550, 700, 850],
                                stride=[80, 110, 140, 170]),
        targeting=point_aim(9, 1, relations=('ally', 'enemy')), cast_=cast(6, 10, 40, R('cooldown')),
        on_release=[{'op': 'pull', 'target': 'caster', 'amount': 900, 'toward': 'point', 'minDistance': 0,
                     'durationTicks': 16},
                    status('leapt', 240, 'positive', dispel=True,
                           rankedModifiers={'attackSpeedPermille': R('haste'), 'moveSpeedPermille': R('stride')},
                           query={'center': 'caster', 'radius': 9, 'relations': ['ally'], 'allowSelf': True})],
        anim='leap',
        effects=[fx(k, 'leap-launch', 'released', 'caster'),
                 fx(k, 'leap-land', 'released'),
                 fx(k, 'leap-haste', 'statusApplied', lifetime='status', statusId='leapt')])
    veil = ability(
        k, 'night-veil', ranks_=ranks(mana=[125, 175, 225], cooldown=[5600, 4800, 4000],
                                      duration=[440, 480, 520], stride=[170, 190, 210]),
        targeting=SELF, cast_=cast(20, 10, R('mana'), R('cooldown')),
        on_release=[status('veiled', R('duration'), 'positive', dispel=False,
                           concealment={'fadeTicks': 40, 'breakOnAttack': True, 'breakOnCast': True},
                           rankedModifiers={'moveSpeedPermille': R('stride')},
                           query={'center': 'caster', 'radius': 4096, 'relations': ['ally'], 'allowSelf': True},
                           filter={'heroes': True})],
        anim='cast',
        effects=[fx(k, 'night-veil-cast', 'released', 'caster'),
                 fx(k, 'night-veil-fall', 'statusApplied', statusId='veiled'),
                 fx(k, 'night-veil-shimmer', 'statusApplied', lifetime='status', statusId='veiled')])
    return [moonfall, arrow, leap, veil]


# --- Duskreaper (Shadow Fiend) --------------------------------------------------------
def duskreaper():
    k = 'duskreaper'
    ring = ability(
        k, 'dusk-ring', ranks_=ranks(mana=[75, 80, 85, 90], damage=[90, 160, 230, 300],
                                     stack=[50000, 60000, 70000, 80000]),
        targeting=point_aim(10, 4), cast_=cast(22, 10, R('mana'), 400),
        on_release=[{'op': 'damage', 'target': 'target', 'amount': R('damage'), 'damageType': 'spell',
                     'scale': {'source': 'stacks', 'status': 'dusk', 'permille': R('stack')}},
                    status('dusk', 320, stacking={'max': 8, 'scope': 'ability'})],
        anim='slam',
        effects=[fx(k, 'dusk-ring-blast', 'released'),
                 fx(k, 'dusk-ring-hit', 'damaged')])
    soul = {'op': 'status', 'target': 'caster', 'id': 'souls', 'amount': 0, 'lifetime': 'permanent',
            'polarity': 'positive', 'dispel': False, 'rankedModifiers': {'damage': R('soul')},
            'stacking': {'max': 16, 'scope': 'ability', 'lossOnDeathPermille': 500}}
    harvest = passive(
        k, 'soul-harvest', ranks(soul=[2, 3, 4, 5]),
        triggers=[{'id': 'reap', 'event': 'kill', 'operations': [soul]},
                  {'id': 'reap-hero', 'event': 'kill', 'filter': {'heroes': True},
                   'operations': [soul, soul, soul, soul]}],
        effects=[fx(k, 'soul-harvest-soul', 'kill'),
                 fx(k, 'soul-harvest-souls', 'statusApplied', lifetime='status', statusId='souls')])
    dread = passive(
        k, 'dread', ranks(armor=[-3, -4, -5, -6]),
        aura={'radius': 17, 'meleeOnly': False},
        on_release=[status('dread', 1, dispel=False, rankedModifiers={'armor': R('armor')})],
        effects=[fx(k, 'dread-mark', 'statusApplied', lifetime='status', statusId='dread')])
    dread['targeting'] = {'kind': 'self', 'relations': ['enemy'], 'allowSelf': False, 'alive': True,
                          'visible': True, 'range': 0, 'outOfRange': 'reject'}
    hymn = ability(
        k, 'hymn-of-souls', ranks_=ranks(mana=[150, 175, 200], cooldown=[4800, 4400, 4000],
                                         damage=[200, 325, 450], fear=[40, 60, 80], slow=[-200, -250, -300]),
        targeting=SELF, cast_=cast(56, 16, R('mana'), R('cooldown')),
        on_release=[{'op': 'damage', 'target': 'target', 'amount': R('damage'), 'damageType': 'spell',
                     'query': {'center': 'caster', 'radius': 14, 'relations': ['enemy']}},
                    status('terror', R('fear'), fear=True,
                           query={'center': 'caster', 'radius': 14, 'relations': ['enemy']}),
                    status('wilted', 200, rankedModifiers={'moveSpeedPermille': R('slow')},
                           query={'center': 'caster', 'radius': 14, 'relations': ['enemy']})],
        anim='soul_burst',
        effects=[fx(k, 'hymn-of-souls-gather', 'accepted', 'caster'),
                 fx(k, 'hymn-of-souls-release', 'released', 'caster'),
                 fx(k, 'hymn-of-souls-hit', 'damaged'),
                 fx(k, 'hymn-of-souls-fear', 'statusApplied', lifetime='status', statusId='terror')])
    return [ring, harvest, dread, hymn]


# --- Nullfang (Anti-Mage) -------------------------------------------------------------
def nullfang():
    k = 'nullfang'
    sever = passive(
        k, 'mana-sever', ranks(burn=[25, 30, 35, 40], share=[16, 24, 32, 40]),
        triggers=[{'id': 'sever', 'event': 'weaponHit', 'operations': [
            {'op': 'drain', 'target': 'target', 'resource': 'mana', 'amount': R('burn'),
             'scale': {'source': 'target', 'stat': 'maxMana', 'permille': R('share')},
             'restoreCaster': False, 'damageType': 'hero', 'damagePerDrainedPermille': 500}]}],
        effects=[fx(k, 'mana-sever-burn', 'drained')])
    skitter = ability(
        k, 'skitter', ranks_=ranks(reach=[13, 14, 15, 16], cooldown=[480, 400, 320, 240]),
        targeting=point_aim(R('reach'), 1, relations=('ally', 'enemy')), cast_=cast(16, 6, 60, R('cooldown')),
        on_release=[{'op': 'teleport', 'target': 'caster', 'amount': 3, 'destination': 'point',
                     'preserveOffset': False}],
        anim='dash',
        effects=[fx(k, 'skitter-out', 'released', 'caster'),
                 fx(k, 'skitter-in', 'teleported')])
    ward = ability(
        k, 'spellward', ranks_=ranks(resist=[850, 750, 650, 550], mana=[45, 50, 55, 60],
                                     cooldown=[600, 440, 280, 120]),
        targeting=SELF, cast_=cast(0, 4, R('mana'), R('cooldown')),
        innate=[{'op': 'status', 'target': 'caster', 'id': 'resistance', 'amount': 0, 'lifetime': 'untilDeath',
                 'polarity': 'positive', 'dispel': False, 'damageTakenPermille': {'spell': R('resist')}}],
        on_release=[status('ward', 48, 'positive', 'caster', False)],
        triggers=[{'id': 'reflect', 'event': 'targeted', 'whileStatus': 'ward', 'reflect': True, 'operations': []}],
        anim='cast',
        effects=[fx(k, 'spellward-cast', 'released', 'caster'),
                 fx(k, 'spellward-shell', 'statusApplied', lifetime='status', statusId='ward')])
    void = ability(
        k, 'emptiness', ranks_=ranks(mana=[100, 200, 300], per=[800, 950, 1100]),
        targeting=unit_aim(['enemy'], 9), cast_=cast(12, 12, R('mana'), 2800),
        on_release=[{'op': 'damage', 'target': 'target', 'amount': 0, 'damageType': 'spell',
                     'scale': {'source': 'target', 'stat': 'missingMana', 'permille': R('per')},
                     'query': {'center': 'target', 'radius': 7, 'relations': ['enemy']}},
                    status('emptied', 12, stun=True)],
        anim='thrust',
        effects=[fx(k, 'emptiness-collapse', 'released'),
                 fx(k, 'emptiness-hit', 'damaged')])
    return [sever, skitter, ward, void]


# --- Still Hour (Faceless Void) -------------------------------------------------------
def still_hour():
    k = 'still-hour'
    backstep = ability(
        k, 'backstep', ranks_=ranks(cooldown=[960, 720, 480, 240]),
        targeting=point_aim(10, 1, relations=('ally', 'enemy')), cast_=cast(10, 4, 40, R('cooldown')),
        on_release=[{'op': 'pull', 'target': 'caster', 'amount': 1000, 'toward': 'point', 'minDistance': 0,
                     'durationTicks': 9},
                    {'op': 'heal', 'target': 'caster', 'amount': 0,
                     'scale': {'source': 'caster', 'stat': 'damageTaken', 'ticks': 80, 'permille': 1000}}],
        anim='backstep',
        effects=[fx(k, 'backstep-out', 'released', 'caster'),
                 fx(k, 'backstep-in', 'released'),
                 fx(k, 'backstep-rewind', 'healed')])
    hours = ability(
        k, 'slow-hours', ranks_=ranks(duration=[280, 320, 360, 400], slow=[-200, -250, -300, -350],
                                      burn=[10, 16, 22, 28]),
        targeting=SELF, cast_=cast(4, 8, 75, 720),
        on_release=[status('dilated', R('duration'), freezeCooldowns=True,
                           rankedModifiers={'moveSpeedPermille': R('slow')},
                           periodic={'intervalTicks': 40, 'damage': R('burn'), 'damageType': 'spell'},
                           query={'center': 'caster', 'radius': 11, 'relations': ['enemy']})],
        anim='cast',
        effects=[fx(k, 'slow-hours-wave', 'released', 'caster'),
                 fx(k, 'slow-hours-mark', 'statusApplied', lifetime='status', statusId='dilated')])
    moment = passive(
        k, 'stilled-moment', ranks(bonus=[15, 20, 25, 30]),
        triggers=[{'id': 'lock', 'event': 'weaponHit', 'chancePermille': 180, 'operations': [
            status('locked', 26, stun=True),
            {'op': 'damage', 'target': 'target', 'amount': R('bonus'), 'damageType': 'spell'},
            {'op': 'damage', 'target': 'target', 'amount': 0, 'damageType': 'hero',
             'scale': {'source': 'caster', 'stat': 'attackDamage', 'permille': 1000}}]}],
        effects=[fx(k, 'stilled-moment-lock', 'statusApplied', lifetime='status', statusId='locked'),
                 fx(k, 'stilled-moment-strike', 'statusApplied', statusId='locked')])
    inside = {'center': 'point', 'radius': 7, 'relations': ['enemy', 'ally']}
    frozen = status('stilled', 10, dispel=False, stun=True, freezeCooldowns=True, lifetime='instance', query=inside)
    dome = ability(
        k, 'still-dome', ranks_=ranks(mana=[150, 225, 300], cooldown=[5600, 5000, 4400], duration=[160, 180, 200]),
        targeting=point_aim(9, 7, relations=('enemy', 'ally')), cast_=cast(14, 16, R('mana'), R('cooldown')),
        persistent={'durationTicks': R('duration'), 'intervalTicks': 4, 'anchor': 'point', 'pulse': [frozen]},
        piercesSpellImmunity=True,
        on_release=[frozen,
                    {'op': 'vision', 'id': 'dome', 'target': 'point', 'amount': R('duration'), 'radius': 8,
                     'ignoreTerrain': False, 'endsWithCaster': False}],
        anim='slam',
        effects=[fx(k, 'still-dome-form', 'released'),
                 fx(k, 'still-dome', 'released'),
                 fx(k, 'still-dome-end', 'finished')])
    return [backstep, hours, moment, dome]


# --- Twigshade (Riki) -----------------------------------------------------------------
def twigshade():
    k = 'twigshade'
    cloud = ability(
        k, 'pollen-cloud', ranks_=ranks(cooldown=[800, 680, 560, 440], miss=[300, 400, 500, 600],
                                        slow=[-150, -200, -250, -300]),
        targeting=point_aim(8, 5), cast_=cast(8, 8, 75, R('cooldown')),
        persistent={'durationTicks': 240, 'intervalTicks': 10, 'anchor': 'point'},
        on_release=[status('dazed', 20, lifetime='instance', silence=True,
                           combatModifiers={'missPermille': R('miss')},
                           rankedModifiers={'moveSpeedPermille': R('slow')})],
        anim='throw',
        effects=[fx(k, 'pollen-cloud-burst', 'released'),
                 fx(k, 'pollen-cloud', 'released'),
                 fx(k, 'pollen-cloud-dazed', 'statusApplied', lifetime='status', statusId='dazed')])
    step = ability(
        k, 'twig-step', ranks_=ranks(cooldown=[640, 480, 320, 160], damage=[30, 50, 70, 90]),
        targeting=unit_aim(['enemy'], 11), cast_=cast(8, 8, 50, R('cooldown')),
        on_release=[{'op': 'teleport', 'target': 'caster', 'amount': 2, 'destination': 'target',
                     'preserveOffset': False, 'behind': True},
                    {'op': 'damage', 'target': 'target', 'amount': R('damage'), 'damageType': 'spell'}],
        anim='lunge',
        effects=[fx(k, 'twig-step-out', 'released', 'caster'),
                 fx(k, 'twig-step-in', 'teleported'),
                 fx(k, 'twig-step-cut', 'damaged')])
    flurry = ability(
        k, 'flurry', ranks_=ranks(mana=[40, 50, 60, 70], cooldown=[840, 720, 600, 480], every=[24, 20, 16, 14]),
        targeting=SELF, cast_=cast(4, 4, R('mana'), R('cooldown')),
        persistent={'durationTicks': 121, 'intervalTicks': R('every'), 'anchor': 'caster'},
        on_release=[status('tricks', 30, 'positive', 'caster', False, lifetime='instance',
                           modifiers={'invulnerable': True, 'rooted': True},
                           disarm=True,
                           concealment={'fadeTicks': 0, 'breakOnAttack': False, 'breakOnCast': False}),
                    {'op': 'damage', 'target': 'target', 'amount': 0, 'damageType': 'hero',
                     'scale': {'source': 'caster', 'stat': 'attackDamage', 'permille': 1000},
                     'query': {'center': 'caster', 'radius': 6, 'relations': ['enemy'], 'order': 'random',
                               'maxTargets': 1}}],
        anim='whirl',
        effects=[fx(k, 'flurry', 'released', 'caster'),
                 fx(k, 'flurry-cut', 'damaged')])
    stillness = passive(
        k, 'stillness', ranks(backstab=[1000, 1400, 1800]),
        innate=[{'op': 'status', 'target': 'caster', 'id': 'unseen', 'amount': 0, 'lifetime': 'untilDeath',
                 'polarity': 'positive', 'dispel': False,
                 'concealment': {'fadeTicks': 40, 'breakOnAttack': True, 'breakOnCast': False,
                                 'regainTicks': 200}}],
        combatModifiers={'attackBonus': {'amount': 0, 'manaCost': 0, 'weapon': 'melee', 'blockedBySilence': False,
                                         'fromBehindDegrees': 105,
                                         'scale': {'source': 'mapStat', 'of': 'caster', 'stat': 'agi',
                                                   'permille': R('backstab')}}},
        effects=[fx(k, 'stillness-backstab', 'enhancedHit')])
    return [cloud, step, flurry, stillness]


# ---------------------------------------------------------------------------------------
# Effects: palettes (linear RGB peaks, bodies and tails) and layer roles.

def grad(peak, body, tail, attack=0.1, mid=0.45, a=1.0):
    return [(0, [0, 0, 0, 0]), (attack, list(peak) + [a]), (mid, list(body) + [0.8 * a]), (1, list(tail) + [0])]


def late(peak, tail, at_=0.8, a=1.0):
    """Gathering: alpha peaks late."""
    return [(0, [0, 0, 0, 0]), (at_, list(peak) + [a]), (1, list(tail) + [0])]


def hold(c, a=1.0, fade_in=0.1, fade_out=0.85):
    return [(0, list(c) + [0]), (fade_in, list(c) + [a]), (fade_out, list(c) + [a]), (1, list(c) + [0])]


WIND = ((1.5, 1.85, 2.2), (0.5, 0.8, 1.2), (0.1, 0.25, 0.5))
MOON = ((2.0, 1.95, 2.5), (0.85, 0.8, 1.5), (0.25, 0.18, 0.6))
SOUL = ((1.7, 0.9, 2.4), (0.65, 0.18, 1.2), (0.18, 0.02, 0.4))
NULL = ((1.3, 1.45, 2.8), (0.38, 0.38, 1.7), (0.1, 0.05, 0.55))
TIME = ((1.6, 1.35, 2.5), (0.6, 0.42, 1.45), (0.15, 0.08, 0.45))
POLLEN = ((1.8, 1.55, 2.1), (0.8, 0.6, 1.1), (0.25, 0.12, 0.4))
STEEL = ((2.2, 2.25, 2.5), (1.0, 1.05, 1.3), (0.2, 0.22, 0.35))
WHITE_HOT = ((3.0, 3.0, 3.2),)
FOLLOW = {'follow': 'emitter'}


def P(pal, **kw):
    return grad(*pal, **kw)


def flash(id, pal, sz, h, life_=0.3, t=0.0, tex='soft-dot-wide', boost=2.5, follow=False):
    return layer(id, 'Flash', burst(1, t), life(life_), at(h, **(FOLLOW if follow else {})),
                 size([(0, 0.3), (0.15, 1.0), (1, 0.6)], sz, sz),
                 colour(P(pal, attack=0.08, mid=0.35), shift=(0, 0.1, boost)), spin(), board(tex))


def rays(id, pal, sz, h, life_=0.35, t=0.0, boost=3.0):
    return layer(id, 'Rays', burst(1, t), life(life_), at(h), size([(0, 0.2), (0.15, 1.0), (1, 0.7)], sz, sz),
                 colour(P(pal, attack=0.08, mid=0.35), shift=(0, 0.1, boost)), spin(), board('burst-flash'))


def gring(id, pal, d0, d1, life_, h=0.4, t=0.0, tex='ring-clean', boost=2.5, follow=False, count=1, hi=None):
    return layer(id, 'Ground ring', burst(count, t), life(life_, hi or life_), at(h, **(FOLLOW if follow else {})),
                 size([(0, d0 / d1), (0.35, 0.8), (1, 1.0)], d1, d1),
                 colour(P(pal, attack=0.08, mid=0.4), shift=(0, 0.2, boost)), spin(), ground(tex, 0.4))


def implode_ring(id, pal, d0, d1, life_, h=0.4, t=0.0, tex='ring-thick', boost=2.0, follow=True):
    return layer(id, 'Gathering ring', burst(1, t), life(life_), at(h, **(FOLLOW if follow else {})),
                 size([(0, 1.0), (0.7, 0.45), (1, d1 / d0)], d0, d0),
                 colour(late(pal[0], pal[1], 0.85), shift=(0, 0.2, boost)), spin(0, 360, -60, -60), ground(tex, 0.4))


def smear(id, pal, d0, d1, rate, dur, life_, h=0.45, t=0.0, tex='ring-wispy', boost=1.2):
    return layer(id, 'Smear rings', stream(rate, dur, t), life(life_), at(h), size([(0, d0 / d1), (1, 1.0)], d1, d1),
                 colour(P(pal), 0.5, 1.0, (0, 0.15, boost)), spin(), ground(tex, 0.5))


def pool(id, pal, d, life_, t=0.0, lo=0.3, hi=0.5, follow=False, count=1):
    return layer(id, 'Ground glow', burst(count, t), life(life_), at(0.3, **(FOLLOW if follow else {})),
                 size([(0, 0.4), (0.25, 1.0), (1, 1.05)], d, d), colour(P(pal), lo, hi, (0, 0.1, 0.4)),
                 ground('soft-disc', 0.3))


def shade(id, d, life_, a=0.45, t=0.0, c=(0.04, 0.02, 0.07), follow=False):
    """A dark covering pool that makes the light around it read (alpha)."""
    return layer(id, 'Shade', burst(1, t), life(life_), at(0.15, **(FOLLOW if follow else {})),
                 size([(0, 0.6), (0.2, 1.0), (1, 1.05)], d, d),
                 colour([(0, list(c) + [0]), (0.15, list(c) + [a]), (0.7, list(c) + [a * 0.7]), (1, list(c) + [0])]),
                 board('asset.effects.vfx.mote', facing='ground', blend='alpha', soft=0.2))


def sigil(id, pal, d, life_, t=0.0, turn=40.0, tex='bloom-sigil', boost=1.4, follow=False, h=0.15, lo=1.0):
    return layer(id, 'Sigil', burst(1, t), life(life_), at(h, **(FOLLOW if follow else {})),
                 size([(0, 0.3), (0.12, 1.0), (1, 1.06)], d, d),
                 colour(grad(*pal, attack=0.08, mid=0.5), lo, lo, (0, 0.15, boost)), spin(0, 360, turn, turn),
                 ground(tex, 0.3))


def sparks(id, pal, count, speed, life_, h=1.5, radius=0.6, t=0.0, gravity=-10.0, drag=2.2, sz=0.5,
           stretch=0.05, boost=3.0, follow=False, shape='sphere'):
    return layer(id, 'Sparks', burst(count, t), life(life_[0], life_[1]),
                 at(h, shape, radius=radius, fill='surface', **(FOLLOW if follow else {})),
                 ('launch', {'direction': 'outward', 'speed': list(speed)}),
                 ('physics', {'gravity': [0, gravity, 0], 'drag': drag}),
                 size([(0, 0.3), (0.06, 1.0), (1, 0.0)], sz * 0.6, sz, stretch=stretch),
                 colour(P(pal, attack=0.06, mid=0.35), 1.0, 5.0, (0, 0.25, boost)), board('pin-dot', facing='velocity'))


def glints(id, pal, rate, dur, life_, radius=2.0, h=2.0, t=0.0, rise=2.0, orbit=(60, 200), sz=(0.3, 1.2),
           speed=(1, 3), boost=2.0, follow=False, tex='star-glint', shape='cylinder', height=2.0):
    return layer(id, 'Glints', stream(rate, dur, t), life(*life_),
                 ('shape', dict({'shape': shape, 'radius': radius, 'height': height, 'inner': 0.3,
                                 'offset': [0, h, 0]}, **(FOLLOW if follow else {}))),
                 ('launch', {'direction': 'up', 'speed': list(speed)}), ('orbit', {'speed': list(orbit)}),
                 ('physics', {'gravity': [0, rise, 0], 'drag': 0.8}),
                 size(TWINKLE, *sz), colour(P(pal, attack=0.15, mid=0.5), 1.0, 4.0, (0, 0.2, boost)), spin(),
                 board(tex))


def column(id, pal, rate, dur, radius, speed, life_, t=0.0, sz=(0.8, 1.6), stretch=0.12, tex='soft-beam-thin',
           gravity=10.0, h=0.3, boost=2.0, follow=False, lo=0.5, hi=1.6):
    return layer(id, 'Column', stream(rate, dur, t), life(*life_),
                 ('shape', dict({'shape': 'cylinder', 'radius': radius, 'height': 0.3, 'offset': [0, h, 0]},
                                **(FOLLOW if follow else {}))),
                 ('launch', {'direction': 'up', 'speed': list(speed)}), ('physics', {'gravity': [0, gravity, 0]}),
                 size([(0, 1.0), (1, 0.5)], *sz, stretch=stretch), colour(P(pal, attack=0.1, mid=0.4), lo, hi, (0, 0.1, boost)),
                 board(tex, facing='velocity'))


def smoke(id, c, rate, dur, life_, radius, h, sz, t=0.0, a=0.5, rise=3.0, speed=(1, 3), soft=1.0, follow=False,
          direction='cone', drag=0.6, ends=False, turb=1.5):
    sp = stream(rate, dur, t)
    if ends:
        sp = ('spawner', dict(sp[1], ends='effect', fade=0.6))
    return layer(id, 'Smoke', sp, life(*life_),
                 ('shape', dict({'shape': 'cylinder', 'radius': radius, 'height': 1.0, 'offset': [0, h, 0]},
                                **(FOLLOW if follow else {}))),
                 ('launch', {'direction': direction, 'angle': 35, 'speed': list(speed)}),
                 ('physics', {'gravity': [0, rise, 0], 'drag': drag}),
                 ('turbulence', {'strength': turb, 'scale': 2.0, 'speed': 0.6}),
                 size([(0, 0.5), (1, 1.0)], *sz), spin(0, 360, -30, 30), ('flipbook', {'first': 14, 'last': 63}),
                 colour([(0, list(c) + [0]), (0.2, list(c) + [a]), (0.6, [x * 0.8 for x in c] + [a * 0.6]),
                         (1, [x * 0.6 for x in c] + [0])]),
                 board('fire-smoke', blend='alpha', soft=soft))


def light(id, colour_hex, reach, height, intensity, dur, t=0, sustain=False):
    return {'id': id, 'enabled': True, 'startTick': t, 'shape': 'light', 'sustain': sustain, 'colour': colour_hex,
            'accent': colour_hex, 'durationTicks': dur, 'count': 1, 'size': reach, 'height': height,
            'intensity': intensity}


def sound(id, asset, volume=0.6, pitch=1.0, t=0, dur=60, loop=False):
    return {'id': id, 'enabled': True, 'startTick': t, 'shape': 'sound',
            'sound': {'asset': asset, 'role': 'audio', 'index': 1, 'volume': volume, 'pitch': pitch, 'loop': loop,
                      'fadeInTicks': 0, 'fadeOutTicks': 6, 'referenceDistance': 8, 'maxDistance': 50},
            'colour': '#ffffff', 'accent': '#ffffff', 'durationTicks': dur, 'count': 1, 'size': 0.5, 'height': 0}


MAGIC = 'asset.audio.combat.magic-%d'
EFFECTS = {}


def effect(key, name, title, ticks, graphs, layers=(), looping=False, description=''):
    EFFECTS[(key, name)] = {'id': f'effect.lanes.{key}.{name}', 'name': title, 'description': description,
                            'durationTicks': ticks, 'loop': looping, 'layers': list(layers), 'graphs': graphs}


# --- Projectile pieces: a head riding the delivery and a trail left in the world.
def head(id, pal, sz, tex='soft-dot-wide', boost=2.5, rate=24.0):
    return layer(id, 'Head', stream(rate), life(0.12, 0.2), at(0.0, **FOLLOW),
                 size([(0, 0.6), (0.3, 1.0), (1, 1.3)], sz * 0.8, sz),
                 colour(P(pal, attack=0.2, mid=0.6), shift=(0, 0.1, boost)), spin(), board(tex))


def trail(id, pal, width, life_, rate=60.0, boost=1.5, tex='asset.effects.vfx.wake'):
    return layer(id, 'Trail', stream(rate), life(life_), at(0.0), size([(0, 1.0), (1, 0.3)], width, width),
                 colour([(0, list(pal[0]) + [1]), (0.3, list(pal[1]) + [0.8]), (1, list(pal[2]) + [0])],
                        shift=(0, 0.15, boost)),
                 ('ribbon', {'texture': tex, 'blend': 'additive', 'tiling': 2.0}))


def shed(id, pal, rate, life_, radius=0.4, speed=(0.5, 2.5), sz=(0.2, 0.7), boost=2.0, tex='star-glint', gravity=0.0):
    return layer(id, 'Shed motes', stream(rate), life(*life_), at(0.0, 'sphere', radius=radius),
                 ('launch', {'direction': 'random', 'speed': list(speed)}),
                 ('physics', {'gravity': [0, gravity, 0], 'drag': 2.0}),
                 size(TWINKLE, *sz), colour(P(pal, attack=0.1, mid=0.5), 1.0, 4.0, (0, 0.2, boost)), spin(),
                 board(tex))


def all_effects():
    # ===== Galedart: pale silver-blue wind.
    k = 'galedart'
    effect(k, 'snare-shot-cast', 'Snare Shot cast', 16, [
        flash('flash', WIND, 3.0, 3.0, 0.2, boost=2.0),
        layer('swirl', 'Swirl', burst(1), life(0.4), at(2.8), size([(0, 0.4), (1, 1.0)], 3.5, 3.5),
              colour(P(WIND), shift=(0, 0.1, 1.5)), spin(0, 360, 400, 400), board('swirl-blur'))],
        [sound('sound', 'asset.audio.combat.pierce-2', 0.5, 1.3)])
    effect(k, 'snare-shot-flight', 'Snare Shot flight', 40, [
        head('head', WIND, 1.6), head('glint', WIND, 2.2, 'star-glint', 3.0, 16.0),
        trail('rope', WIND, 0.9, 0.35),
        layer('coil', 'Wind coil', stream(70), life(0.35, 0.5), at(0.0, 'ring', radius=0.6, height=0.0),
              ('orbit', {'speed': [600, 800], 'axis': [1, 0, 0]}), size([(0, 0.4), (0.3, 1.0), (1, 0.0)], 0.35, 0.6),
              colour(P(WIND, attack=0.1), 1.0, 3.0, (0, 0.2, 2.5)), board('pin-dot')),
        shed('motes', WIND, 30, (0.4, 0.8))])
    effect(k, 'snare-shot-hit', 'Snare Shot hit', 24, [
        flash('flash', WIND, 4.0, 2.5, 0.25),
        gring('ring', WIND, 0.6, 5.0, 0.35, h=2.0),
        sparks('sparks', WIND, 24, (8, 14), (0.25, 0.5), h=2.5, gravity=0, sz=0.45)])
    # The bind: wind-rope bands wrapping the body, tight and turning; a taut ring at the feet.
    effect(k, 'snare-shot-bind', 'Snare Shot bind', 40, [
        layer('bands', 'Rope bands', ('spawner', {'mode': 'stream', 'rate': 26, 'duration': 0, 'ends': 'effect',
                                                  'fade': 0.3}), life(0.5, 0.7),
              ('shape', {'shape': 'ring', 'radius': 1.6, 'height': 3.2, 'offset': [0, 2.2, 0], 'follow': 'emitter'}),
              ('orbit', {'speed': [380, 460]}), size([(0, 0.0), (0.2, 1.0), (0.8, 1.0), (1, 0.0)], 1.6, 2.2, stretch=0.1),
              colour(P(WIND, attack=0.2, mid=0.6), 1.5, 3.5, (0, 0.2, 2.5)), board('soft-beam-thin', facing='velocity')),
        layer('tie', 'Tie ring', ('spawner', {'mode': 'stream', 'rate': 3, 'duration': 0, 'ends': 'effect', 'fade': 0.3}),
              life(0.6, 0.6), at(2.4, **FOLLOW), size([(0, 1.3), (1, 0.8)], 4.6, 4.6),
              colour(late(WIND[0], WIND[1], 0.5), 1.5, 1.8, (0, 0.2, 2.5)), spin(0, 360, 200, 200),
              ground('ring-wispy', 0.4)),
        layer('feet', 'Feet ring', ('spawner', {'mode': 'burst', 'count': 1, 'ends': 'effect', 'fade': 0.3}),
              life(30.0), at(0.3, **FOLLOW), size([(0, 0.5), (0.01, 1.0), (1, 1.0)], 4.0, 4.0),
              colour([(0, [0.5, 0.8, 1.2, 0]), (0.003, [0.5, 0.8, 1.2, 0.8]), (1, [0.5, 0.8, 1.2, 0.8])], shift=(0, 0.1, 1.0)),
              spin(0, 360, -90, -90), ground('swirl-blur', 0.3))], looping=True)

    effect(k, 'piercing-gust-charge', 'Piercing Gust charge', 42, [
        implode_ring('gather', WIND, 9.0, 1.5, 1.0, h=0.4),
        layer('drawn', 'Drawn wind', stream(70, 0.9), life(0.3, 0.4), at(3.0, 'sphere', radius=5.0, inner=0.7),
              ('launch', {'direction': 'outward', 'speed': [-18, -13]}),
              size([(0, 0.4), (0.7, 1.0), (1, 0.4)], 0.4, 0.8, stretch=0.04),
              colour(late(WIND[0], WIND[1], 0.7), 1.0, 3.0, (0, 0.2, 2.5)), board('pin-dot', facing='velocity')),
        layer('core', 'Gathered core', stream(20, 1.0), life(0.15, 0.25), at(3.0),
              size([(0, 0.5), (1, 1.0)], 1.5, 2.5), colour(late(WIND[0], WIND[1], 0.5), 0.6, 1.4, (0, 0.1, 2.0)),
              board('soft-dot-wide')),
        layer('vortex', 'Vortex', burst(1), life(1.0), at(3.0), size([(0, 2.0), (1, 5.0)], 1.0, 1.0),
              colour(late(WIND[0], WIND[1], 0.9), shift=(0, 0.1, 1.2)), spin(0, 360, -500, -500), board('swirl'))],
        [sound('sound', 'asset.audio.spells.frost-impact', 0.35, 1.6)])
    effect(k, 'piercing-gust-release', 'Piercing Gust release', 24, [
        flash('flash', WIND, 8.0, 3.0, 0.25, boost=3.0),
        rays('rays', WIND, 10.0, 3.0),
        gring('ring', WIND, 1.0, 12.0, 0.4, tex='ring-thick', boost=3.0),
        sparks('blow', WIND, 40, (14, 26), (0.25, 0.5), h=2.5, radius=1.0, gravity=0, sz=0.6)],
        [sound('sound', 'asset.audio.combat.pierce-3', 0.8, 0.7), light('light', '#a8d4ff', 12, 3, 22, 10)])
    effect(k, 'piercing-gust-flight', 'Piercing Gust flight', 40, [
        head('head', WIND, 3.0, boost=2.5), head('spear', WIND, 3.5, 'star-glint', 4.0, 18.0),
        trail('wake', WIND, 3.0, 0.45, rate=80, boost=2.0),
        trail('core', ((2.6, 2.7, 3.0), (1.2, 1.5, 2.0), (0.2, 0.3, 0.5)), 1.0, 0.3, rate=80, boost=2.0),
        layer('streaks', 'Air streaks', stream(90), life(0.25, 0.45), at(0.0, 'sphere', radius=1.2),
              ('launch', {'direction': 'outward', 'speed': [4, 9]}), ('physics', {'drag': 2.5}),
              size([(0, 0.2), (0.1, 1.0), (1, 0.0)], 0.5, 0.9, stretch=0.08),
              colour(P(WIND, attack=0.06), 1.0, 3.0, (0, 0.2, 2.5)), board('pin-dot', facing='velocity')),
        layer('dust', 'Ground wake', stream(30), life(0.5, 0.8), at(-1.6, 'disc', radius=1.2),
              ('launch', {'direction': 'outward', 'speed': [2, 5]}), ('physics', {'drag': 1.5}),
              size([(0, 1.0), (1, 2.2)], 1.2, 2.0), colour(P(WIND, mid=0.3), 0.3, 0.6, (0, 0.1, 0.8)), spin(),
              board('soft-dot-wide')),
        shed('motes', WIND, 45, (0.5, 1.0), radius=1.0, speed=(1, 4))],
        [sound('sound', 'asset.audio.spells.frost-impact', 0.5, 1.8)])
    effect(k, 'piercing-gust-hit', 'Piercing Gust hit', 24, [
        flash('flash', WIND, 4.5, 2.5, 0.22),
        sparks('sparks', WIND, 22, (8, 14), (0.25, 0.45), h=2.5, gravity=0, sz=0.5),
        layer('puff', 'Puff', burst(5), life(0.4, 0.6), at(2.0, 'sphere', radius=0.8),
              ('launch', {'direction': 'outward', 'speed': [3, 6]}), ('physics', {'drag': 2.0}),
              size([(0, 1.0), (1, 2.5)], 1.2, 1.8), colour(P(WIND, mid=0.3), 0.4, 0.7, (0, 0.1, 1.0)), spin(),
              board('soft-dot-wide'))], [sound('sound', 'asset.audio.combat.pierce-1', 0.5, 1.0)])

    effect(k, 'tailwind-cast', 'Tailwind cast', 24, [
        gring('ring', WIND, 1.0, 9.0, 0.45, tex='ring-wispy', boost=2.0),
        layer('swirl', 'Swirl', burst(1), life(0.5), at(0.4), size([(0, 0.3), (1, 1.0)], 7.0, 7.0),
              colour(P(WIND), shift=(0, 0.1, 1.5)), spin(0, 360, 360, 360), ground('swirl-blur', 0.4)),
        column('lift', WIND, 60, 0.3, 1.6, (8, 16), (0.3, 0.5), sz=(0.5, 1.0))],
        [sound('sound', 'asset.audio.spells.frost-impact', 0.35, 1.9)])
    effect(k, 'tailwind-run', 'Tailwind', 40, [
        layer('streams', 'Wind streams', ('spawner', {'mode': 'stream', 'rate': 40, 'duration': 0, 'ends': 'effect',
                                                      'fade': 0.3}), life(0.35, 0.55),
              ('shape', {'shape': 'cylinder', 'radius': 1.8, 'height': 3.5, 'inner': 0.7, 'offset': [0, 1.8, 0]}),
              ('orbit', {'speed': [300, 420]}), ('launch', {'direction': 'up', 'speed': [0.5, 2]}),
              size([(0, 0.0), (0.2, 1.0), (1, 0.0)], 1.0, 1.6, stretch=0.1),
              colour(P(WIND, attack=0.2), 1.5, 3.5, (0, 0.2, 2.5)), board('soft-beam-thin', facing='velocity')),
        layer('wake', 'Wake', ('spawner', {'mode': 'stream', 'rate': 16, 'duration': 0, 'ends': 'effect', 'fade': 0.3}),
              life(0.4, 0.6), at(1.2, 'sphere', radius=0.8), size([(0, 0.6), (1, 1.6)], 1.2, 1.8),
              colour(P(WIND, attack=0.2, mid=0.4), 0.2, 0.45, (0, 0.1, 0.6)), board('soft-dot-wide')),
        layer('feet', 'Feet swirl', ('spawner', {'mode': 'stream', 'rate': 3, 'duration': 0, 'ends': 'effect',
                                                 'fade': 0.3}), life(0.7), at(0.3, **FOLLOW),
              size([(0, 0.8), (1, 1.1)], 4.5, 4.5), colour(P(WIND, attack=0.3, mid=0.6), 1.0, 1.4, (0, 0.15, 1.8)),
              spin(0, 360, 300, 300), ground('swirl-blur', 0.3))], looping=True)

    effect(k, 'hail-of-darts-cast', 'Hail of Darts cast', 20, [
        flash('flash', WIND, 4.0, 3.0, 0.2),
        sparks('darts', WIND, 18, (16, 24), (0.2, 0.3), h=3.0, radius=0.3, gravity=0, drag=1.0, sz=0.5, stretch=0.06),
        gring('ring', WIND, 1.0, 6.0, 0.35)], [sound('sound', 'asset.audio.combat.pierce-4', 0.5, 1.4)])
    effect(k, 'hail-of-darts-focus', 'Hail of Darts focus', 40, [
        layer('arms', 'Quickened air', ('spawner', {'mode': 'stream', 'rate': 30, 'duration': 0, 'ends': 'effect',
                                                    'fade': 0.3}), life(0.3, 0.45),
              ('shape', {'shape': 'ring', 'radius': 1.3, 'height': 0.6, 'offset': [0, 2.8, 0], 'follow': 'emitter'}),
              ('orbit', {'speed': [500, 700]}), size([(0, 0.0), (0.3, 1.0), (1, 0.0)], 1.0, 1.5, stretch=0.08),
              colour(P(WIND, attack=0.2), 1.5, 3.5, (0, 0.2, 2.5)), board('soft-beam-thin', facing='velocity')),
        layer('feet', 'Feet ring', ('spawner', {'mode': 'stream', 'rate': 2.5, 'duration': 0, 'ends': 'effect',
                                                'fade': 0.3}), life(0.6), at(0.3, **FOLLOW),
              size([(0, 0.6), (1, 1.0)], 4.4, 4.4), colour(P(WIND), 1.2, 1.5, (0, 0.2, 2.2)), spin(),
              ground('ring-clean', 0.3))], looping=True)
    # The mark: rings closing on the target like a hunter's sight.
    effect(k, 'hail-of-darts-mark', 'Hail of Darts mark', 40, [
        layer('sight', 'Closing rings', ('spawner', {'mode': 'stream', 'rate': 2.5, 'duration': 0, 'ends': 'effect',
                                                     'fade': 0.3}), life(0.6), at(0.4, **FOLLOW),
              size([(0, 2.0), (1, 0.9)], 3.5, 3.5), colour(late(WIND[0], WIND[1], 0.6), 1.6, 1.8, (0, 0.25, 3.0)),
              ground('ring-clean', 0.3)),
        layer('pin', 'Pin', ('spawner', {'mode': 'stream', 'rate': 5, 'duration': 0, 'ends': 'effect', 'fade': 0.3}),
              life(0.3), at(5.4, **FOLLOW), size([(0, 0.6), (0.5, 1.0), (1, 0.6)], 2.6, 2.6),
              colour(P(WIND, attack=0.3, mid=0.6), 1.5, 2.0, (0, 0.2, 3.0)), spin(45, 45), board('cross-glint'))],
        looping=True)

    # ===== Moonleap: moon-white and lilac.
    k = 'moonleap'
    effect(k, 'moonfall-cast', 'Moonfall cast', 48, [
        flash('glow', MOON, 9.0, 7.0, 0.5, boost=1.5),
        gring('edge', MOON, 4.0, 18.0, 0.6, tex='ring-thick', boost=2.0),
        smear('wave', MOON, 3.0, 18.0, 20, 0.35, 0.35),
        sigil('sigil', MOON, 10.0, 1.2, turn=30),
        layer('sky', 'Sky glints', stream(60, 0.6), life(0.6, 1.2),
              ('shape', {'shape': 'disc', 'radius': 9.0, 'offset': [0, 9.0, 0]}),
              ('launch', {'direction': 'up', 'speed': [-3, -1]}), size(TWINKLE, 0.3, 1.0),
              colour(P(MOON, attack=0.15), 1.0, 4.0, (0, 0.15, 2.0)), spin(), board('star-glint'))],
        [sound('sound', 'asset.audio.spells.radiant-chime', 0.5, 1.2)])
    # A star falls on each one hit: a path from the night sky to the target, a trail, then a burst.
    effect(k, 'moonfall-star', 'Moonfall star', 44, [
        layer('star', 'Falling star', burst(1), life(0.32),
              ('path', {'from': 'emitter', 'fromOffset': [-5.0, 24.0, 3.0], 'to': 'emitter', 'toOffset': [0, 0.8, 0],
                        'progress': {'keys': [{'t': 0, 'v': [0]}, {'t': 1, 'v': [1]}]}, 'arc': 0.0}),
              ('emit', {'when': 'death', 'count': [1, 1]}, 'land'),
              ('emit', {'when': 'distance', 'interval': 0.3}, 'tail'),
              size([(0, 1.0), (1, 1.0)], 3.0, 3.0), colour([(0, [2.5, 2.4, 3.0, 1]), (1, [2.5, 2.4, 3.0, 1])],
                                                         shift=(0, 0.05, 1.5)), board('star-glint')),
        layer('tail', 'Tail', ('spawner', {'mode': 'event', 'layer': 'star', 'event': 'tail'}), life(0.25, 0.4),
              size([(0, 1.6), (1, 0.4)], 1.0, 1.4), colour(P(MOON, attack=0.05, mid=0.3), 1.0, 2.0, (0, 0.15, 2.0)),
              board('soft-dot-wide')),
        layer('burst', 'Impact', ('spawner', {'mode': 'event', 'layer': 'star', 'event': 'land'}), life(0.3),
              size([(0, 0.3), (0.15, 1.0), (1, 0.5)], 7.0, 7.0), colour(P(MOON, attack=0.08, mid=0.3), shift=(0, 0.1, 3.0)),
              spin(), board('burst-flash')),
        layer('ring', 'Impact ring', ('spawner', {'mode': 'event', 'layer': 'star', 'event': 'land'}), life(0.4),
              ('shape', {'shape': 'point', 'offset': [0, -0.4, 0]}), size([(0, 0.15), (0.4, 0.8), (1, 1.0)], 6.0, 6.0),
              colour(P(MOON, attack=0.08), shift=(0, 0.2, 2.5)), spin(), board('ring-clean', facing='ground', soft=0.4)),
        layer('shards', 'Shards', ('spawner', {'mode': 'event', 'layer': 'star', 'event': 'land'}), life(0.3, 0.6),
              ('launch', {'direction': 'random', 'speed': [7, 13]}), ('physics', {'gravity': [0, -12, 0], 'drag': 2.0}),
              size([(0, 0.3), (0.06, 1.0), (1, 0.0)], 0.3, 0.5, stretch=0.05),
              colour(P(MOON, attack=0.06), 1.0, 5.0, (0, 0.2, 3.0)), board('pin-dot', facing='velocity'))],
        [sound('sound', 'asset.audio.combat.magic-2', 0.55, 0.8, t=12)])

    effect(k, 'moon-arrow-cast', 'Moon Arrow cast', 16, [
        flash('flash', MOON, 3.5, 3.0, 0.2), rays('rays', MOON, 5.0, 3.0, 0.25)],
        [sound('sound', 'asset.audio.combat.pierce-2', 0.5, 0.9)])
    effect(k, 'moon-arrow-flight', 'Moon Arrow flight', 40, [
        head('head', MOON, 2.0, boost=3.0), head('glint', MOON, 2.6, 'star-glint', 3.5, 14.0),
        trail('ribbon', MOON, 1.2, 0.6, rate=60, boost=2.0),
        shed('motes', MOON, 30, (0.6, 1.2), speed=(0.3, 1.5), gravity=1.0)],
        [sound('sound', 'asset.audio.spells.radiant-chime', 0.3, 1.6)])
    effect(k, 'moon-arrow-hit', 'Moon Arrow hit', 40, [
        flash('flash', MOON, 7.0, 2.5, 0.3, boost=3.0),
        rays('rays', MOON, 10.0, 2.5, 0.35),
        gring('ring', MOON, 1.0, 9.0, 0.45, tex='ring-thick', boost=2.5),
        sparks('shards', MOON, 36, (9, 16), (0.3, 0.6), h=2.5, sz=0.5),
        glints('glints', MOON, 40, 0.3, (0.6, 1.1), radius=1.5, h=1.5)],
        [sound('sound', 'asset.audio.combat.magic-4', 0.7, 0.8), light('light', '#d9d0ff', 10, 3, 18, 14)])
    effect(k, 'moon-arrow-stun', 'Moonstruck', 40, [
        layer('stars', 'Circling stars', ('spawner', {'mode': 'burst', 'count': 4, 'ends': 'effect', 'fade': 0.2}),
              life(60.0), ('shape', {'shape': 'ring', 'radius': 1.2, 'offset': [0, 5.0, 0], 'follow': 'emitter'}),
              ('orbit', {'speed': [220, 220]}), size([(0, 1.0), (1, 1.0)], 1.8, 2.2),
              colour([(0, [2.0, 1.9, 2.5, 1]), (1, [2.0, 1.9, 2.5, 1])], shift=(0, 0.1, 1.0)), spin(0, 360, 90, 90),
              board('star-glint'))], looping=True)

    effect(k, 'leap-launch', 'Leap launch', 24, [
        gring('ring', MOON, 1.0, 7.0, 0.35, tex='ring-wispy', boost=2.0),
        layer('dust', 'Kick dust', burst(8), life(0.4, 0.6), at(0.4, 'ring', radius=1.0),
              ('launch', {'direction': 'outward', 'speed': [3, 6]}), ('physics', {'drag': 2.5}),
              size([(0, 1.0), (1, 2.4)], 1.0, 1.6), colour(P(MOON, mid=0.3), 0.3, 0.6, (0, 0.05, 0.5)), spin(),
              board('soft-dot-wide')),
        column('streaks', MOON, 80, 0.2, 1.2, (12, 20), (0.25, 0.4), sz=(0.4, 0.8))],
        [sound('sound', 'asset.audio.spells.frost-impact', 0.3, 2.0)])
    effect(k, 'leap-land', 'Leap landing', 40, [
        flash('flash', MOON, 5.0, 1.2, 0.25, t=0.4),
        gring('ring', MOON, 1.0, 9.0, 0.4, t=0.4, tex='ring-thick', boost=2.5),
        layer('crescent', 'Crescent', burst(1, 0.4), life(0.6), at(0.25), size([(0, 0.6), (0.2, 1.0), (1, 1.05)], 6.0, 6.0),
              colour(P(MOON, attack=0.1, mid=0.5), shift=(0, 0.1, 1.5)), spin(0, 360, 60, 60), ground('swirl-blur', 0.3)),
        sparks('sparks', MOON, 18, (6, 10), (0.25, 0.45), h=0.6, t=0.4, gravity=-6, sz=0.4)])
    effect(k, 'leap-haste', 'Leap haste', 40, [
        layer('glints', 'Quick glints', ('spawner', {'mode': 'stream', 'rate': 10, 'duration': 0, 'ends': 'effect',
                                                     'fade': 0.3}), life(0.5, 0.8),
              ('shape', {'shape': 'ring', 'radius': 1.2, 'offset': [0, 2.6, 0], 'follow': 'emitter'}),
              ('orbit', {'speed': [300, 400]}), ('launch', {'direction': 'up', 'speed': [0.5, 1.5]}),
              size(TWINKLE, 1.6, 2.4), colour(P(MOON, attack=0.2), 1.5, 3.0, (0, 0.15, 2.5)), spin(),
              board('star-glint'))], looping=True)

    # Night Veil: a moon rises over her, the night washes over the forest, a veil of light falls.
    k_veil = [
        layer('moon', 'Moon', burst(1), life(2.6), at(16.0), size([(0, 0.2), (0.2, 1.0), (0.8, 1.05), (1, 1.1)], 16.0, 16.0),
              colour([(0, [0, 0, 0, 0]), (0.15, [1.8, 1.75, 2.3, 1]), (0.7, [1.0, 0.95, 1.6, 0.85]), (1, [0.3, 0.2, 0.7, 0])],
                     shift=(0, 0.05, 1.0)), board('soft-dot-tight')),
        layer('halo', 'Moon halo', burst(1), life(2.6), at(16.0), size([(0, 0.2), (0.25, 1.0), (1, 1.2)], 30.0, 30.0),
              colour([(0, [0, 0, 0, 0]), (0.2, [0.45, 0.35, 1.0, 0.5]), (0.7, [0.25, 0.18, 0.7, 0.35]), (1, [0.1, 0.05, 0.3, 0])],
                     shift=(0, 0.15, 0.3)), board('soft-dot-wide')),
        layer('corona', 'Corona', burst(1), life(2.4), at(16.0), size([(0, 0.4), (0.25, 1.0), (1, 1.15)], 22.0, 22.0),
              colour(P(MOON, attack=0.2, mid=0.6), shift=(0, 0.1, 1.2)), spin(0, 360, 12, 12), board('ring-wispy')),
        layer('beams', 'Moonbeams', stream(40, 1.4, 0.2), life(0.6, 1.0),
              ('shape', {'shape': 'cylinder', 'radius': 3.0, 'height': 1.0, 'offset': [0, 15.0, 0]}),
              ('launch', {'direction': 'up', 'speed': [-26, -18]}), ('physics', {'drag': 0.3}),
              size([(0, 0.6), (0.3, 1.0), (1, 0.6)], 1.2, 2.6, stretch=0.5),
              colour(P(MOON, attack=0.2, mid=0.5), 0.4, 1.2, (0, 0.1, 1.5)), board('soft-beam', facing='velocity')),
        flash('flash', MOON, 9.0, 3.0, 0.35, t=0.2, boost=2.5),
        rays('rays', MOON, 18.0, 3.0, 0.45, t=0.2, boost=3.0),
        layer('night', 'Night wave', burst(1, 0.2), life(1.4), at(0.6), size([(0, 0.05), (0.5, 0.75), (1, 1.0)], 80.0, 80.0),
              colour([(0, [0, 0, 0, 0]), (0.08, [1.3, 1.1, 2.3, 1]), (0.5, [0.5, 0.3, 1.2, 0.7]), (1, [0.1, 0.03, 0.4, 0])],
                     shift=(0, 0.2, 2.0)), spin(), ground('ring-clean', 0.6)),
        smear('wake', MOON, 4.0, 50.0, 8, 0.5, 0.8, t=0.2, boost=0.2),
        sigil('sigil', MOON, 16.0, 2.6, t=0.15, turn=25, boost=2.0),
        pool('pool', MOON, 22.0, 2.0, t=0.2, lo=0.15, hi=0.25),
        layer('starfall', 'Starfall', stream(60, 1.8, 0.25), life(0.8, 1.6),
              ('shape', {'shape': 'disc', 'radius': 22.0, 'offset': [0, 12.0, 0]}),
              ('launch', {'direction': 'up', 'speed': [-10, -5]}), ('physics', {'drag': 0.4}),
              size([(0, 0.2), (0.15, 1.0), (1, 0.4)], 0.6, 1.6, stretch=0.08),
              colour(P(MOON, attack=0.1, mid=0.5), 1.0, 5.0, (0, 0.15, 2.5)), board('pin-dot', facing='velocity')),
        glints('rise', MOON, 70, 1.6, (1.0, 1.8), radius=10.0, h=0.5, t=0.3, rise=3.0, orbit=(20, 80), sz=(0.4, 1.4),
               speed=(1, 4))]
    effect(k, 'night-veil-cast', 'Night Veil', 120, k_veil,
           [sound('sound', 'asset.audio.spells.radiant-chime', 0.9, 0.6),
            sound('sound2', 'asset.audio.spells.level-up', 0.5, 0.7, t=8),
            light('light', '#b9a8ff', 30, 10, 28, 80, t=8)])
    effect(k, 'night-veil-fall', 'Night Veil falls', 60, [
        column('beam', MOON, 30, 0.6, 0.8, (-30, -20), (0.4, 0.6), sz=(1.2, 2.0), stretch=0.4, tex='soft-beam',
               gravity=0, h=14.0, lo=0.4, hi=1.0),
        gring('ring', MOON, 1.0, 7.0, 0.5, t=0.4, tex='ring-thick'),
        glints('glints', MOON, 40, 0.8, (0.6, 1.2), radius=1.6, h=0.5, t=0.4, rise=4.0)])
    effect(k, 'night-veil-shimmer', 'Night Veil shimmer', 40, [
        layer('motes', 'Moon motes', ('spawner', {'mode': 'stream', 'rate': 5, 'duration': 0, 'ends': 'effect',
                                                  'fade': 0.4}), life(1.2, 1.8),
              ('shape', {'shape': 'cylinder', 'radius': 1.6, 'height': 3.5, 'inner': 0.4, 'offset': [0, 1.5, 0],
                         'follow': 'emitter'}),
              ('launch', {'direction': 'up', 'speed': [0.3, 1.0]}), size(TWINKLE, 1.3, 2.0),
              colour(P(MOON, attack=0.2), 1.0, 2.0, (0, 0.1, 1.4)), spin(), board('star-glint'))], looping=True)

    # ===== Duskreaper: violet souls and black shadow.
    k = 'duskreaper'
    DARK = (0.05, 0.01, 0.08)
    # Night pass (2026-11-23): only the rising flames read at the game camera; the 0.35 s ring and the
    # dark pool were lost on the cyan night ground. Now a violet glow pool and a ring that holds the
    # blast's edge for half a second, a hotter shock ring, bigger flames and souls that linger.
    effect(k, 'dusk-ring-blast', 'Dusk Ring', 56, [
        shade('shade', 12.0, 1.4, a=0.7),
        pool('pool', SOUL, 10.0, 0.9, lo=0.7, hi=0.9),
        flash('flash', SOUL, 9.0, 1.5, 0.3, boost=3.0),
        gring('ring', SOUL, 2.0, 11.0, 0.4, tex='ring-thick', boost=4.0),
        layer('edge', 'Edge', burst(1), life(0.7), at(0.4), size([(0, 0.7), (0.15, 1.0), (1, 1.04)], 8.4, 8.4),
              colour([(0, [0, 0, 0, 0]), (0.1, list(SOUL[0]) + [1]), (0.5, list(SOUL[1]) + [0.8]),
                      (1, list(SOUL[2]) + [0])], shift=(0, 0.25, 3.0)), spin(0, 360, 90, 90), ground('ring-wispy', 0.4)),
        smear('wisps', SOUL, 2.0, 10.0, 22, 0.3, 0.3, boost=2.0),
        layer('scorch', 'Scorch', burst(1), life(1.8), at(0.08), size([(0, 0.6), (0.1, 1.0), (1, 1.0)], 9.0, 9.0),
              colour([(0, [1, 1, 1, 0]), (0.08, [1, 1, 1, 0.95]), (0.6, [1, 1, 1, 0.75]), (1, [1, 1, 1, 0])]), spin(),
              board('ground-scorch', facing='ground', blend='alpha', soft=0.0)),
        layer('flames', 'Shadow flames', stream(90, 0.45), life(0.45, 0.8),
              ('shape', {'shape': 'ring', 'radius': 3.6, 'height': 0.3, 'offset': [0, 0.4, 0]}),
              ('launch', {'direction': 'cone', 'angle': 10, 'speed': [10, 18]}), ('physics', {'drag': 1.6}),
              size([(0, 0.6), (0.3, 1.0), (1, 0.3)], 1.6, 2.8, stretch=0.18),
              colour(P(SOUL, attack=0.08, mid=0.4), 0.8, 2.2, (0, 0.25, 2.6)), board('soft-beam', facing='velocity')),
        column('core', SOUL, 60, 0.35, 1.8, (16, 28), (0.3, 0.5), sz=(1.2, 2.4), tex='soft-beam', boost=2.8),
        smoke('smoke', DARK, 26, 0.4, (0.7, 1.1), 3.0, 1.2, (2.5, 5.0), a=0.7, rise=5.0, speed=(3, 7)),
        sparks('sparks', SOUL, 40, (10, 18), (0.3, 0.7), h=1.0, radius=3.0, gravity=-6, sz=0.8, shape='ring'),
        glints('souls', SOUL, 50, 0.5, (0.8, 1.4), radius=3.4, h=1.0, rise=5.0, orbit=(-120, 120), tex='soft-dot-tight',
               sz=(0.6, 1.2))],
        [sound('sound', 'asset.audio.combat.shell-2', 0.6, 0.7), sound('sound2', 'asset.audio.combat.magic-1', 0.5, 0.6),
         light('light', '#a060ff', 14, 2, 24, 24)])
    effect(k, 'dusk-ring-hit', 'Dusk Ring burn', 24, [
        flash('flash', SOUL, 3.5, 2.2, 0.2),
        column('wisps', SOUL, 30, 0.25, 0.8, (5, 9), (0.3, 0.5), sz=(0.5, 0.9), h=1.0)])
    effect(k, 'soul-harvest-soul', 'Soul', 64, [
        layer('soul', 'Soul', burst(1), life(0.9),
              ('path', {'from': 'emitter', 'fromOffset': [0, 2.0, 0], 'to': 'caster', 'toOffset': [0, 3.0, 0],
                        'progress': {'keys': [{'t': 0, 'v': [0]}, {'t': 0.3, 'v': [0.1]}, {'t': 1, 'v': [1]}]},
                        'arc': 5.0}),
              ('emit', {'when': 'distance', 'interval': 0.25}, 'wake'), ('emit', {'when': 'death'}, 'home'),
              size([(0, 0.5), (0.2, 1.0), (1, 0.8)], 1.6, 1.6),
              colour([(0, [0, 0, 0, 0]), (0.15, [1.8, 1.1, 2.6, 1]), (1, [1.4, 0.7, 2.4, 1])], shift=(0, 0.1, 1.8)),
              board('soft-dot-wide')),
        layer('wake', 'Soul wake', ('spawner', {'mode': 'event', 'layer': 'soul', 'event': 'wake'}), life(0.3, 0.5),
              size([(0, 1.0), (1, 0.2)], 0.6, 0.9), colour(P(SOUL, attack=0.05, mid=0.3), 1.0, 2.0, (0, 0.2, 1.8)),
              board('soft-dot-tight')),
        layer('home', 'Taken', ('spawner', {'mode': 'event', 'layer': 'soul', 'event': 'home'}), life(0.3),
              size([(0, 0.4), (0.2, 1.0), (1, 0.5)], 3.5, 3.5), colour(P(SOUL, attack=0.1), shift=(0, 0.1, 2.5)),
              board('soft-dot-wide')),
        layer('rise', 'Rising', burst(1), life(0.5), at(1.0), size([(0, 0.3), (0.2, 1.0), (1, 1.4)], 3.0, 3.0),
              colour(P(SOUL, attack=0.1, mid=0.4), shift=(0, 0.1, 1.5)), spin(), board('ring-wispy', facing='ground'))])
    effect(k, 'soul-harvest-souls', 'Souls kept', 80, [
        layer('lights', 'Soul lights', ('spawner', {'mode': 'burst', 'count': 3, 'ends': 'effect', 'fade': 0.3}),
              life(600.0), ('shape', {'shape': 'ring', 'radius': 1.3, 'offset': [0, 3.0, 0], 'follow': 'emitter'}),
              ('orbit', {'speed': [90, 90]}), size([(0, 1.0), (1, 1.0)], 1.6, 2.0),
              colour([(0, [1.2, 0.6, 2.0, 0.8]), (1, [1.2, 0.6, 2.0, 0.8])], 0.8, 1.2, (0, 0.1, 1.0)),
              board('soft-dot-tight'))], looping=True)
    effect(k, 'dread-mark', 'Dread', 80, [
        layer('sink', 'Sinking shadow', ('spawner', {'mode': 'stream', 'rate': 4, 'duration': 0, 'ends': 'effect',
                                                     'fade': 0.4}), life(1.0, 1.5),
              ('shape', {'shape': 'cylinder', 'radius': 1.2, 'height': 1.0, 'offset': [0, 2.0, 0], 'follow': 'emitter'}),
              ('launch', {'direction': 'up', 'speed': [-1.5, -0.5]}), size([(0, 0.3), (0.3, 1.0), (1, 0.6)], 1.4, 2.0),
              colour(P(SOUL, attack=0.3, mid=0.6), 1.0, 2.0, (0, 0.2, 1.6)), board('soft-dot-tight')),
        layer('crack', 'Weak ring', ('spawner', {'mode': 'stream', 'rate': 0.8, 'duration': 0, 'ends': 'effect',
                                                 'fade': 0.4}), life(2.0), at(0.3, **FOLLOW),
              size([(0, 0.9), (1, 1.0)], 3.8, 3.8), colour(hold(SOUL[1], 0.7, 0.3, 0.7), shift=(0, 0.15, 1.0)),
              spin(0, 360, -20, 20), ground('ring-wispy', 0.3))], looping=True)

    effect(k, 'hymn-of-souls-gather', 'Hymn of Souls gathering', 60, [
        shade('shade', 18.0, 1.6, a=0.55),
        implode_ring('ring', SOUL, 26.0, 3.0, 1.4),
        layer('drawn', 'Drawn souls', stream(90, 1.3), life(0.5, 0.7), at(2.5, 'sphere', radius=11.0, inner=0.6),
              ('launch', {'direction': 'outward', 'speed': [-22, -16]}), ('physics', {'drag': 0.3}),
              size([(0, 0.3), (0.6, 1.0), (1, 0.5)], 0.5, 1.0, stretch=0.05),
              colour(late(SOUL[0], SOUL[1], 0.7), 1.0, 3.0, (0, 0.2, 2.5)), board('soft-dot-tight', facing='velocity')),
        layer('vortex', 'Vortex', burst(1), life(1.4), at(0.3), size([(0, 2.0), (1, 0.6)], 10.0, 10.0),
              colour(late(SOUL[0], SOUL[1], 0.8), shift=(0, 0.2, 1.5)), spin(0, 360, -260, -260), ground('swirl', 0.3)),
        smoke('smoke', DARK, 20, 1.3, (0.8, 1.2), 2.0, 0.6, (2.0, 4.0), a=0.6, rise=4.0)],
        [sound('sound', 'asset.audio.spells.frost-impact', 0.5, 0.45)])
    # The hymn: souls fly out in every direction, each with a ribbon tail; a dark shock wave.
    effect(k, 'hymn-of-souls-release', 'Hymn of Souls', 80, [
        shade('shade', 30.0, 1.6, a=0.6),
        flash('flash', SOUL, 14.0, 3.0, 0.35, boost=3.0),
        rays('rays', SOUL, 18.0, 3.0, 0.4),
        gring('shock', SOUL, 2.0, 30.0, 0.5, tex='ring-thick', boost=3.5),
        smear('wave', SOUL, 3.0, 28.0, 30, 0.5, 0.4),
        layer('souls', 'Souls', burst(36), life(0.55, 0.7), at(2.2, 'ring', radius=1.0),
              ('launch', {'direction': 'outward', 'speed': [24, 28]}), ('physics', {'drag': 0.2}),
              ('emit', {'when': 'distance', 'interval': 0.35}, 'tail'),
              size([(0, 0.4), (0.1, 1.0), (1, 0.6)], 1.4, 1.8),
              colour([(0, [0, 0, 0, 0]), (0.05, [2.4, 1.8, 3.0, 1]), (0.6, [1.5, 0.7, 2.4, 1]), (1, [0.5, 0.1, 1.0, 0])],
                     shift=(0, 0.1, 1.5)), board('soft-dot-wide')),
        layer('tail', 'Soul tails', ('spawner', {'mode': 'event', 'layer': 'souls', 'event': 'tail'}), life(0.35),
              size([(0, 1.0), (1, 0.2)], 1.0, 1.0),
              colour([(0, [1.3, 0.6, 2.2, 1]), (0.5, [0.6, 0.15, 1.2, 0.7]), (1, [0.1, 0.0, 0.3, 0])], shift=(0, 0.2, 1.5)),
              ('ribbon', {'texture': 'asset.effects.vfx.wake', 'blend': 'additive', 'tiling': 1.0})),
        column('pillar', SOUL, 80, 0.5, 2.0, (25, 40), (0.4, 0.6), sz=(1.5, 3.0), tex='soft-beam', boost=2.5, gravity=15),
        smoke('smoke', DARK, 40, 0.3, (0.6, 1.0), 2.5, 1.0, (3.0, 6.0), a=0.6, speed=(10, 16), direction='outward',
              drag=2.0, rise=1.0),
        sparks('sparks', SOUL, 60, (16, 28), (0.4, 0.8), h=2.0, radius=1.5, gravity=-4, sz=0.6, shape='ring'),
        glints('motes', SOUL, 50, 1.0, (1.0, 1.8), radius=12.0, h=0.5, rise=3.0, t=0.2, tex='soft-dot-tight',
               sz=(0.4, 1.0))],
        [sound('sound', 'asset.audio.combat.shell-4', 0.8, 0.6), sound('sound2', 'asset.audio.spells.frost-impact', 0.7, 0.5),
         light('light', '#a050ff', 28, 4, 30, 40)])
    effect(k, 'hymn-of-souls-hit', 'Hymn of Souls hit', 24, [
        flash('flash', SOUL, 4.0, 2.5, 0.22), sparks('sparks', SOUL, 16, (7, 12), (0.25, 0.45), h=2.5, gravity=0, sz=0.45)])
    effect(k, 'hymn-of-souls-fear', 'Terror', 40, [
        layer('wisps', 'Dread wisps', ('spawner', {'mode': 'stream', 'rate': 14, 'duration': 0, 'ends': 'effect',
                                                   'fade': 0.3}), life(0.5, 0.8),
              ('shape', {'shape': 'ring', 'radius': 1.0, 'offset': [0, 4.6, 0], 'follow': 'emitter'}),
              ('orbit', {'speed': [-300, 300]}), ('launch', {'direction': 'up', 'speed': [0.5, 2.0]}),
              size([(0, 0.3), (0.3, 1.0), (1, 0.4)], 1.6, 2.4),
              colour(P(SOUL, attack=0.2), 1.5, 3.0, (0, 0.25, 2.5)), board('soft-dot-tight'))], looping=True)

    # ===== Nullfang: blue-violet arcane, white cuts.
    k = 'nullfang'
    # Night pass (2026-11-23): a 3 m flash and tiny shards at chest height, lost in the fight. Now a
    # crisp cut of blue-violet: a bright flash, a slash ring round the body, shards and mana motes
    # bleeding upward. Still under half a second, so it never hides the struck unit.
    effect(k, 'mana-sever-burn', 'Mana Sever', 24, [
        flash('flash', NULL, 4.5, 2.4, 0.2, boost=3.0),
        rays('cut', NULL, 5.0, 2.4, 0.18, boost=3.5),
        sparks('shards', NULL, 22, (8, 14), (0.25, 0.45), h=2.4, gravity=-8, sz=0.8, boost=3.5),
        gring('ring', NULL, 0.8, 4.5, 0.3, h=2.2, tex='ring-thick', boost=3.0),
        glints('motes', NULL, 40, 0.15, (0.4, 0.7), radius=1.0, h=2.0, rise=6.0, orbit=(-200, 200),
               tex='soft-dot-tight', sz=(0.4, 0.8), boost=2.5)],
        [sound('sound', 'asset.audio.combat.spark-2', 0.35, 1.3)])
    effect(k, 'skitter-out', 'Skitter', 28, [
        flash('flash', NULL, 6.0, 2.2, 0.25, boost=3.0),
        rays('rays', NULL, 8.0, 2.2, 0.3),
        gring('ring', NULL, 1.0, 6.0, 0.35),
        layer('streaks', 'Streaks', burst(14), life(0.25, 0.35), at(2.0, 'sphere', radius=0.5, fill='surface'),
              ('launch', {'direction': 'outward', 'speed': [18, 26]}), ('physics', {'drag': 3.0}),
              size([(0, 0.3), (0.1, 1.0), (1, 0.2)], 0.6, 1.0, stretch=0.06),
              colour(P(NULL, attack=0.06), 1.0, 3.0, (0, 0.2, 3.0)), board('soft-beam-thin', facing='velocity')),
        layer('ghost', 'After-image', burst(1), life(0.5), at(2.2), size([(0, 1.0), (1, 0.6)], 4.0, 4.0),
              colour(late(NULL[1], NULL[2], 0.1, 0.6), shift=(0, 0.1, 0.8)), board('soft-dot-wide'))],
        [sound('sound', 'asset.audio.combat.spark-3', 0.5, 0.8)])
    effect(k, 'skitter-in', 'Skitter arrival', 24, [
        flash('flash', NULL, 5.0, 2.2, 0.25, boost=3.0),
        gring('ring', NULL, 1.0, 7.0, 0.35, tex='ring-thick'),
        layer('drawn', 'Drawn glints', burst(20), life(0.2, 0.25), at(2.2, 'sphere', radius=3.0, inner=0.6),
              ('launch', {'direction': 'outward', 'speed': [-14, -10]}),
              size([(0, 0.5), (1, 1.0)], 0.5, 1.0), colour(late(NULL[0], NULL[1], 0.7), 1.0, 3.0, (0, 0.2, 2.5)),
              board('star-glint'))])
    effect(k, 'spellward-cast', 'Spellward cast', 16, [
        flash('flash', STEEL, 4.0, 2.4, 0.2), gring('ring', NULL, 1.0, 6.0, 0.3, tex='ring-thick')],
        [sound('sound', 'asset.audio.spells.frost-impact', 0.4, 1.4)])
    effect(k, 'spellward-shell', 'Spellward', 40, [
        layer('shell', 'Shell', ('spawner', {'mode': 'burst', 'count': 1, 'ends': 'effect', 'fade': 0.2}), life(10.0),
              at(2.3, **FOLLOW), size([(0, 0.6), (0.01, 1.0), (1, 1.0)], 6.0, 6.0),
              colour([(0, [0.7, 0.75, 1.6, 0]), (0.005, [0.7, 0.75, 1.6, 0.9]), (1, [0.7, 0.75, 1.6, 0.9])],
                     shift=(0, 0.1, 1.2)), board('asset.effects.vfx.shell'.replace('asset.effects.fx.', ''))),
        layer('rim', 'Rim', ('spawner', {'mode': 'stream', 'rate': 4, 'duration': 0, 'ends': 'effect', 'fade': 0.2}),
              life(0.4), at(0.3, **FOLLOW), size([(0, 0.8), (1, 1.0)], 5.0, 5.0),
              colour(P(STEEL, attack=0.2), 0.7, 1.0, (0, 0.1, 1.5)), ground('ring-clean', 0.3)),
        layer('glints', 'Glints', ('spawner', {'mode': 'stream', 'rate': 20, 'duration': 0, 'ends': 'effect', 'fade': 0.2}),
              life(0.3, 0.5), ('shape', {'shape': 'sphere', 'radius': 2.8, 'fill': 'surface', 'offset': [0, 2.3, 0],
                                          'follow': 'emitter'}),
              size(TWINKLE, 0.3, 0.7), colour(P(STEEL, attack=0.2), 1.0, 3.0, (0, 0.1, 2.0)), board('star-glint'))],
        looping=True)
    effect(k, 'emptiness-collapse', 'Emptiness', 60, [
        shade('shade', 16.0, 1.4, a=0.6),
        implode_ring('in', NULL, 16.0, 1.0, 0.4, follow=False),
        layer('drawn', 'Drawn light', burst(60), life(0.35, 0.4), at(2.5, 'sphere', radius=7.0, inner=0.5),
              ('launch', {'direction': 'outward', 'speed': [-22, -16]}),
              size([(0, 0.3), (0.7, 1.0), (1, 0.4)], 0.5, 1.0, stretch=0.04),
              colour(late(NULL[0], NULL[1], 0.7), 1.0, 3.0, (0, 0.2, 2.5)), board('pin-dot', facing='velocity')),
        layer('void', 'Void', burst(1), life(0.45), at(2.5), size([(0, 4.0), (0.8, 1.2), (1, 0.4)], 1.0, 1.0),
              colour([(0, [0.02, 0.01, 0.05, 0]), (0.3, [0.02, 0.01, 0.05, 0.9]), (1, [0.02, 0.01, 0.05, 0.9])]),
              board('asset.effects.vfx.mote', blend='alpha')),
        flash('flash', NULL, 14.0, 2.5, 0.35, t=0.38, boost=2.2),
        rays('rays', NULL, 18.0, 2.5, 0.4, t=0.38, boost=2.2),
        column('pillar', NULL, 120, 0.4, 1.4, (35, 50), (0.35, 0.5), t=0.38, sz=(1.0, 2.0), tex='soft-beam', boost=3.0),
        gring('shock', NULL, 2.0, 16.0, 0.45, t=0.38, tex='ring-thick', boost=3.0),
        smear('wave', NULL, 2.0, 15.0, 30, 0.35, 0.35, t=0.38),
        sparks('shards', NULL, 50, (14, 24), (0.35, 0.7), h=2.5, t=0.38, gravity=-8, sz=0.6),
        sigil('rune', NULL, 10.0, 1.0, t=0.38, turn=-60)],
        [sound('sound', 'asset.audio.spells.frost-impact', 0.6, 0.55), sound('sound2', 'asset.audio.combat.spark-4', 0.8, 0.6, t=15),
         light('light', '#7d7dff', 16, 3, 26, 24, t=14)])
    effect(k, 'emptiness-hit', 'Emptiness hit', 24, [
        flash('flash', NULL, 4.0, 2.4, 0.22, t=0.38),
        sparks('shards', NULL, 16, (8, 13), (0.25, 0.45), h=2.4, t=0.38, sz=0.45)])

    # ===== Still Hour: violet stopped time, pale silver motes.
    k = 'still-hour'
    effect(k, 'backstep-out', 'Backstep', 32, [
        sigil('clock', TIME, 6.0, 0.6, turn=-240, boost=2.0, h=0.2),
        layer('ghost', 'After-image', burst(1), life(0.6), at(2.4), size([(0, 1.0), (1, 0.8)], 4.5, 4.5),
              colour(late(TIME[1], TIME[2], 0.1, 0.7), shift=(0, 0.1, 1.0)), board('soft-dot-wide')),
        layer('swirl', 'Reverse swirl', burst(1), life(0.5), at(2.4), size([(0, 1.0), (1, 0.3)], 4.0, 4.0),
              colour(P(TIME), shift=(0, 0.1, 1.5)), spin(0, 360, -600, -600), board('swirl-blur')),
        glints('motes', TIME, 50, 0.25, (0.4, 0.7), radius=1.5, h=0.5, orbit=(-300, -150), sz=(0.3, 0.8))],
        [sound('sound', 'asset.audio.spells.frost-impact', 0.4, 1.2)])
    effect(k, 'backstep-in', 'Backstep arrival', 40, [
        flash('flash', TIME, 5.0, 2.4, 0.25, t=0.22),
        gring('ring', TIME, 1.0, 8.0, 0.4, t=0.22, tex='ring-thick'),
        smear('ripple', TIME, 1.0, 9.0, 16, 0.25, 0.35, t=0.22)])
    effect(k, 'backstep-rewind', 'Rewind', 40, [
        layer('spiral', 'Rewinding motes', stream(60, 0.4), life(0.5, 0.7),
              ('shape', {'shape': 'cylinder', 'radius': 2.4, 'height': 3.5, 'inner': 0.8, 'offset': [0, 0.6, 0],
                         'follow': 'emitter'}),
              ('orbit', {'speed': [-400, -280]}), ('launch', {'direction': 'outward', 'speed': [-4, -2]}),
              size(TWINKLE, 0.4, 0.9), colour(P(TIME, attack=0.15), 1.0, 3.0, (0, 0.15, 2.0)), board('star-glint')),
        flash('glow', TIME, 5.0, 2.5, 0.6, boost=1.2, follow=True)])
    effect(k, 'slow-hours-wave', 'Slow Hours', 60, [
        flash('flash', TIME, 8.0, 2.5, 0.3),
        sigil('dial', TIME, 22.0, 1.4, turn=-15, boost=1.5),
        gring('wave', TIME, 2.0, 22.0, 0.7, tex='ring-thick', boost=2.5),
        smear('ripple', TIME, 2.0, 22.0, 16, 0.4, 0.6),
        glints('stilled', TIME, 80, 0.5, (1.0, 1.6), radius=11.0, h=0.8, rise=0.0, orbit=(-10, 10), speed=(0, 0.3),
               sz=(0.3, 1.0))],
        [sound('sound', 'asset.audio.spells.frost-impact', 0.6, 0.6)])
    effect(k, 'slow-hours-mark', 'Slowed hours', 80, [
        layer('dial', 'Slow dial', ('spawner', {'mode': 'burst', 'count': 1, 'ends': 'effect', 'fade': 0.4}), life(60.0),
              at(0.2, **FOLLOW), size([(0, 0.6), (0.005, 1.0), (1, 1.0)], 4.6, 4.6),
              colour([(0, list(TIME[1]) + [0]), (0.004, list(TIME[1]) + [0.9]), (1, list(TIME[1]) + [0.9])],
                     shift=(0, 0.15, 1.6)), spin(0, 360, -20, -20), ground('bloom-sigil', 0.3)),
        layer('drip', 'Falling motes', ('spawner', {'mode': 'stream', 'rate': 5, 'duration': 0, 'ends': 'effect',
                                                    'fade': 0.4}), life(1.2, 1.6),
              ('shape', {'shape': 'cylinder', 'radius': 1.2, 'height': 1.0, 'offset': [0, 4.0, 0], 'follow': 'emitter'}),
              ('launch', {'direction': 'up', 'speed': [-1.2, -0.6]}), size(TWINKLE, 0.3, 0.6),
              colour(P(TIME, attack=0.2), 0.8, 2.0, (0, 0.1, 1.2)), board('star-glint'))], looping=True)
    effect(k, 'stilled-moment-lock', 'Stilled Moment', 40, [
        layer('shell', 'Stopped time', ('spawner', {'mode': 'burst', 'count': 1, 'ends': 'effect', 'fade': 0.15}),
              life(10.0), at(2.2, **FOLLOW), size([(0, 1.3), (0.005, 1.0), (1, 1.0)], 5.5, 5.5),
              colour([(0, [0.7, 0.5, 1.6, 0]), (0.003, [0.7, 0.5, 1.6, 0.8]), (1, [0.7, 0.5, 1.6, 0.8])],
                     shift=(0, 0.1, 1.0)), board('asset.effects.vfx.shell')),
        layer('still', 'Frozen glints', ('spawner', {'mode': 'burst', 'count': 14, 'ends': 'effect', 'fade': 0.15}),
              life(10.0), ('shape', {'shape': 'sphere', 'radius': 2.6, 'offset': [0, 2.2, 0], 'follow': 'emitter'}),
              size([(0, 1.0), (1, 1.0)], 0.4, 0.8), colour([(0, [1.8, 1.6, 2.6, 1]), (1, [1.8, 1.6, 2.6, 1])],
                                                         1.0, 2.0, (0, 0.1, 1.0)), board('star-glint'))], looping=True)
    effect(k, 'stilled-moment-strike', 'Stilled Moment strike', 24, [
        flash('flash', TIME, 5.0, 2.4, 0.22, boost=3.0),
        gring('ring', TIME, 1.0, 6.0, 0.3, h=2.2, tex='ring-clean'),
        sparks('sparks', TIME, 18, (8, 13), (0.25, 0.45), h=2.4, gravity=0, sz=0.45)],
        [sound('sound', 'asset.audio.combat.blunt-3', 0.6, 0.8)])

    # Still Dome: everything inside stops. A flash and a ring as it forms; a held dome of
    # stopped time (shell, rim, two slow dials, motes hanging still, a warped edge); a collapse.
    effect(k, 'still-dome-form', 'Still Dome forms', 40, [
        flash('flash', TIME, 11.0, 4.0, 0.3, boost=2.5),
        rays('rays', TIME, 24.0, 4.0, 0.45),
        gring('ring', TIME, 2.0, 16.0, 0.35, tex='ring-thick', boost=3.5),
        layer('in', 'Closing ring', burst(1), life(0.3), at(0.5), size([(0, 2.2), (1, 1.0)], 15.0, 15.0),
              colour(late(TIME[0], TIME[1], 0.9), shift=(0, 0.2, 3.0)), ground('ring-clean', 0.4)),
        sparks('sparks', TIME, 70, (14, 26), (0.3, 0.6), h=3.5, radius=2.0, gravity=-6, sz=0.6)],
        [sound('sound', 'asset.audio.combat.shell-3', 0.7, 0.55), sound('sound2', 'asset.audio.spells.frost-impact', 0.9, 0.5),
         light('light', '#b28cff', 22, 4, 30, 30)])
    keep = [(0, 0.0), (0.03, 1.0), (0.8, 1.0), (1, 0.0)]
    effect(k, 'still-dome', 'Still Dome', 200, [
        layer('shade', 'Stilled ground', burst(1), life(5.0), at(0.12), size([(0, 1.0), (1, 1.0)], 15.0, 15.0),
              colour([(0, [0.05, 0.02, 0.1, 0]), (0.03, [0.05, 0.02, 0.1, 0.55]), (0.8, [0.05, 0.02, 0.1, 0.55]),
                      (1, [0.05, 0.02, 0.1, 0])]), board('asset.effects.vfx.mote', facing='ground', blend='alpha', soft=0.0)),
        layer('dome', 'Dome', burst(1), life(5.0), at(3.5), size([(0, 0.8), (0.03, 1.0), (1, 1.0)], 16.0, 16.0),
              colour([(0, [0.55, 0.4, 1.4, 0]), (0.03, [0.55, 0.4, 1.4, 0.75]), (0.8, [0.55, 0.4, 1.4, 0.7]),
                      (1, [0.55, 0.4, 1.4, 0])], shift=(0, 0.1, 1.0)), board('asset.effects.vfx.shell')),
        layer('glow', 'Inner glow', burst(1), life(5.0), at(3.5), size([(0, 1.0), (1, 1.0)], 15.0, 15.0),
              colour([(0, [0.4, 0.25, 1.0, 0]), (0.03, [0.4, 0.25, 1.0, 0.35]), (0.8, [0.4, 0.25, 1.0, 0.3]),
                      (1, [0.4, 0.25, 1.0, 0])], shift=(0, 0.1, 0.4)), board('soft-dot-wide')),
        layer('rim', 'Rim', burst(1), life(5.0), at(0.35), size([(0, 1.0), (1, 1.0)], 15.0, 15.0),
              colour([(0, [1.0, 0.8, 2.0, 0]), (0.03, [1.0, 0.8, 2.0, 1]), (0.8, [0.8, 0.6, 1.8, 0.9]), (1, [0.8, 0.6, 1.8, 0])],
                     shift=(0, 0.15, 1.8)), ground('ring-thick', 0.4)),
        layer('dial', 'Dial', burst(1), life(5.0), at(0.2), size([(0, 0.9), (0.03, 1.0), (1, 1.0)], 13.0, 13.0),
              colour([(0, list(TIME[1]) + [0]), (0.03, list(TIME[1]) + [0.85]), (0.8, list(TIME[1]) + [0.8]),
                      (1, list(TIME[1]) + [0])], shift=(0, 0.15, 1.4)), spin(0, 0, 6, 6), ground('bloom-sigil', 0.3)),
        layer('counter', 'Counter dial', burst(1), life(5.0), at(0.25), size([(0, 1.0), (1, 1.0)], 9.0, 9.0),
              colour([(0, list(TIME[1]) + [0]), (0.03, list(TIME[1]) + [0.6]), (0.8, list(TIME[1]) + [0.6]),
                      (1, list(TIME[1]) + [0])], shift=(0, 0.1, 0.3)), spin(0, 0, -10, -10), ground('swirl-blur', 0.3)),
        layer('motes', 'Hanging motes', burst(90), life(5.0), ('shape', {'shape': 'sphere', 'radius': 7.0, 'size': [1, 0.6, 1],
                                                                         'offset': [0, 0.5, 0]}),
              size([(0, 0.0), (0.03, 1.0), (0.8, 1.0), (1, 0.0)], 0.3, 0.9),
              colour([(0, [1.8, 1.6, 2.6, 0]), (0.03, [1.8, 1.6, 2.6, 1]), (0.8, [1.5, 1.2, 2.4, 1]), (1, [1, 0.6, 2, 0])],
                     1.0, 3.0, (0, 0.1, 1.5)), spin(), board('star-glint')),
        layer('curtain', 'Rim light', stream(30, 4.0), life(0.8, 1.2), ('shape', {'shape': 'ring', 'radius': 7.4}),
              ('launch', {'direction': 'up', 'speed': [1, 2.5]}),
              size([(0, 0.0), (0.3, 1.0), (1, 0.0)], 0.6, 1.0, stretch=0.6), colour(P(TIME, attack=0.3), 0.4, 1.0,
                                                                                    (0, 0.15, 1.2)),
              board('soft-beam-thin', facing='velocity'))],
        [light('light', '#9d7bff', 16, 4, 12, 200)])
    effect(k, 'still-dome-end', 'Still Dome ends', 32, [
        flash('flash', TIME, 12.0, 3.5, 0.3, boost=2.5),
        layer('in', 'Collapse', burst(1), life(0.35), at(0.4), size([(0, 1.0), (1, 0.1)], 15.0, 15.0),
              colour(P(TIME, attack=0.05, mid=0.5), shift=(0, 0.2, 2.5)), ground('ring-thick', 0.4)),
        sparks('glints', TIME, 40, (8, 14), (0.4, 0.8), h=3.0, radius=6.0, gravity=0, drag=2.5, sz=0.5)],
        [sound('sound', 'asset.audio.spells.frost-impact', 0.5, 0.8)])

    # ===== Twigshade: lilac pollen, steel cuts, dark violet shadow.
    k = 'twigshade'
    LILAC = (0.62, 0.52, 0.74)
    effect(k, 'pollen-cloud-burst', 'Pollen Cloud burst', 40, [
        flash('flash', POLLEN, 7.0, 1.5, 0.25, boost=1.8),
        gring('ring', POLLEN, 1.0, 11.0, 0.4, tex='ring-wispy', boost=1.5),
        smoke('puffs', LILAC, 60, 0.25, (0.6, 1.0), 1.0, 1.0, (2.5, 5.0), a=0.7, rise=1.0, speed=(8, 14),
              direction='outward', drag=2.5),
        glints('pollen', POLLEN, 120, 0.3, (0.6, 1.2), radius=1.5, h=1.0, speed=(4, 10), rise=1.0, orbit=(-90, 90),
               tex='pin-dot', sz=(0.2, 0.5))],
        [sound('sound', 'asset.audio.combat.acid-2', 0.5, 1.2)])
    effect(k, 'pollen-cloud', 'Pollen Cloud', 240, [
        smoke('cloud', LILAC, 24, 5.4, (1.6, 2.2), 3.8, 1.2, (7.0, 11.0), t=0.2, a=0.5, rise=0.3, speed=(0.2, 1.0),
              direction='random', drag=0.5, turb=2.0),
        layer('drift', 'Drifting pollen', stream(30, 5.6, 0.2), life(1.2, 2.0),
              ('shape', {'shape': 'cylinder', 'radius': 4.6, 'height': 3.0, 'offset': [0, 0.5, 0]}),
              ('launch', {'direction': 'random', 'speed': [0.2, 0.8]}),
              ('turbulence', {'strength': 2.0, 'scale': 2.5, 'speed': 0.8}), size(TWINKLE, 0.15, 0.4),
              colour(P(POLLEN, attack=0.2, mid=0.6), 1.0, 3.0, (0, 0.1, 1.5)), board('pin-dot')),
        layer('edge', 'Cloud edge', stream(1, 5.6), life(1.6, 1.6), at(0.35), size([(0, 0.95), (1, 1.05)], 10.5, 10.5),
              colour(hold(POLLEN[1], 0.45, 0.25, 0.7), shift=(0, 0.1, 0.5)), spin(), ground('ring-wispy', 0.3))])
    effect(k, 'pollen-cloud-dazed', 'Dazed', 40, [
        layer('specks', 'Pollen specks', ('spawner', {'mode': 'stream', 'rate': 10, 'duration': 0, 'ends': 'effect',
                                                      'fade': 0.3}), life(0.6, 0.9),
              ('shape', {'shape': 'ring', 'radius': 1.0, 'offset': [0, 4.6, 0], 'follow': 'emitter'}),
              ('orbit', {'speed': [200, 300]}), size(TWINKLE, 1.2, 1.8),
              colour(P(POLLEN, attack=0.2), 1.5, 3.0, (0, 0.15, 2.0)), board('star-glint'))], looping=True)
    SHADOW = (0.16, 0.08, 0.22)
    effect(k, 'twig-step-out', 'Twig Step', 24, [
        smoke('puff', SHADOW, 50, 0.15, (0.5, 0.8), 1.2, 1.5, (3.5, 5.5), a=0.8, rise=2.0, speed=(3, 6),
              direction='outward', drag=2.5),
        flash('flash', SOUL, 3.5, 2.0, 0.2, boost=1.5)], [sound('sound', 'asset.audio.combat.blade-1', 0.3, 1.5)])
    effect(k, 'twig-step-in', 'Twig Step arrival', 24, [
        smoke('puff', SHADOW, 40, 0.15, (0.5, 0.8), 1.2, 1.5, (3.5, 5.5), a=0.75, rise=2.0, speed=(2, 5),
              direction='outward', drag=2.5),
        glints('glints', SOUL, 40, 0.2, (0.3, 0.6), radius=1.2, h=1.0, speed=(2, 5), sz=(0.3, 0.7))])
    effect(k, 'twig-step-cut', 'Twig Step cut', 20, [
        layer('slash', 'Slash', burst(2), life(0.18, 0.22), at(2.6, 'sphere', radius=0.2),
              ('launch', {'direction': 'random', 'speed': [30, 34]}),
              size([(0, 0.4), (0.2, 1.0), (1, 0.6)], 1.6, 2.0, stretch=0.1),
              colour(P(STEEL, attack=0.05, mid=0.3), shift=(0, 0.05, 3.0)), board('soft-beam-thin', facing='velocity')),
        flash('flash', STEEL, 3.0, 2.6, 0.15),
        sparks('sparks', SOUL, 14, (6, 11), (0.2, 0.4), h=2.6, gravity=-10, sz=0.4)],
        [sound('sound', 'asset.audio.combat.blade-2', 0.6, 1.1)])
    effect(k, 'flurry', 'Flurry', 120, [
        layer('slashes', 'Whirling slashes', stream(36, 2.9), life(0.18, 0.28),
              ('shape', {'shape': 'ring', 'radius': 3.5, 'height': 2.0, 'offset': [0, 1.8, 0], 'follow': 'emitter'}),
              ('orbit', {'speed': [700, 900]}), size([(0, 0.3), (0.2, 1.0), (1, 0.3)], 1.4, 2.2, stretch=0.05),
              colour(P(STEEL, attack=0.1, mid=0.4), 0.8, 2.0, (0, 0.05, 2.5)), board('soft-beam-thin', facing='velocity')),
        layer('wind', 'Whirl', stream(5, 2.9), life(0.4), at(0.4, **FOLLOW), size([(0, 0.7), (1, 1.1)], 12.0, 12.0),
              colour(P(SOUL, attack=0.2, mid=0.5), 0.5, 0.8, (0, 0.1, 1.2)), spin(0, 360, 500, 500),
              ground('swirl-blur', 0.3)),
        layer('leaves', 'Leaves', stream(30, 2.9), life(0.6, 1.0),
              ('shape', {'shape': 'ring', 'radius': 5.0, 'height': 3.0, 'offset': [0, 1.0, 0], 'follow': 'emitter'}),
              ('orbit', {'speed': [400, 550]}), ('launch', {'direction': 'up', 'speed': [0.5, 2.0]}),
              size([(0, 0.6), (1, 0.6)], 0.4, 0.7), spin(0, 360, -600, 600),
              colour([(0, [0.25, 0.18, 0.12, 0]), (0.2, [0.25, 0.18, 0.12, 0.9]), (1, [0.25, 0.18, 0.12, 0])]),
              ('flipbook', {'columns': 2, 'rows': 2, 'last': 3, 'play': 'random'}),
              board('asset.effects.vfx.ash', blend='alpha')),
        smoke('veil', SHADOW, 10, 2.8, (0.7, 1.0), 1.0, 1.0, (2.5, 4.0), a=0.5, rise=1.0, speed=(0.5, 1.5), follow=True)],
        [sound('sound', 'asset.audio.combat.blade-3', 0.4, 1.4), sound('sound2', 'asset.audio.combat.blade-4', 0.4, 1.2, t=30),
         sound('sound3', 'asset.audio.combat.blade-1', 0.4, 1.3, t=60), sound('sound4', 'asset.audio.combat.blade-2', 0.4, 1.2, t=90)])
    effect(k, 'flurry-cut', 'Flurry cut', 16, [
        layer('slash', 'Slash', burst(1), life(0.18), at(2.6, 'sphere', radius=0.2),
              ('launch', {'direction': 'random', 'speed': [28, 32]}),
              size([(0, 0.4), (0.2, 1.0), (1, 0.6)], 1.5, 1.8, stretch=0.1),
              colour(P(STEEL, attack=0.05, mid=0.3), shift=(0, 0.05, 3.0)), board('soft-beam-thin', facing='velocity')),
        sparks('sparks', STEEL, 10, (6, 10), (0.15, 0.3), h=2.6, gravity=-10, sz=0.35)])
    effect(k, 'stillness-backstab', 'Backstab', 24, [
        flash('flash', SOUL, 4.5, 2.6, 0.22, boost=3.0),
        layer('slash', 'Slash', burst(2), life(0.2, 0.25), at(2.6, 'sphere', radius=0.2),
              ('launch', {'direction': 'random', 'speed': [34, 38]}),
              size([(0, 0.4), (0.2, 1.0), (1, 0.6)], 1.8, 2.2, stretch=0.1),
              colour(P(SOUL, attack=0.05, mid=0.3), shift=(0, 0.1, 3.0)), board('soft-beam-thin', facing='velocity')),
        sparks('sparks', SOUL, 22, (8, 14), (0.25, 0.5), h=2.6, gravity=-12, sz=0.45)],
        [sound('sound', 'asset.audio.combat.blade-4', 0.7, 0.9)])


# ---------------------------------------------------------------------------------------
# Words (D112) and kits.

TEXT = {
    'galedart': ('Galedart', 'Archer. Pins foes, pierces lines, outruns every blow.', [
        ('snare-shot', 'Snare Shot', 'Binds a foe to the one behind it. Alone, a short stun.'),
        ('piercing-gust', 'Piercing Gust', 'Charges a gale arrow that pierces every foe in a long line.'),
        ('tailwind', 'Tailwind', 'Evades all attacks and runs faster. Slows foes nearby.'),
        ('hail-of-darts', 'Hail of Darts', 'Attacks at double speed for a while, each dart weaker.')]),
    'moonleap': ('Moonleap', 'Hunter. Leaps in, calls down stars, hides her allies in moonlight.', [
        ('moonfall', 'Moonfall', 'Stars fall on nearby foes. A second strikes the closest.'),
        ('moon-arrow', 'Moon Arrow', 'A long arrow. Stuns longer the farther it flies.'),
        ('leap', 'Leap', 'Leaps ahead. Nearby allies attack and move faster.'),
        ('night-veil', 'Night Veil', 'All allied heroes turn invisible and move faster.')]),
    'duskreaper': ('Duskreaper', 'Reaper. Burns rings of shadow and grows with every soul.', [
        ('dusk-ring', 'Dusk Ring', 'A ring of shadow at the target. Each hit makes the next hurt more.'),
        ('soul-harvest', 'Soul Harvest', 'Kills grant souls: bonus damage. Loses half on death.'),
        ('dread', 'Dread', 'Nearby foes lose armor.'),
        ('hymn-of-souls', 'Hymn of Souls', 'Unleashes souls around him: damage, fear and slow.')]),
    'nullfang': ('Nullfang', 'Duelist. Burns mana, blinks in, punishes the drained.', [
        ('mana-sever', 'Mana Sever', 'Attacks burn mana and deal half of it as damage.'),
        ('skitter', 'Skitter', 'Blinks a short distance.'),
        ('spellward', 'Spellward', 'Resists spells. Active: reflects targeted spells.'),
        ('emptiness', 'Emptiness', 'Damage for the target\'s missing mana, to it and foes around it.')]),
    'still-hour': ('Still Hour', 'Warrior. Steps through time and stops it around him.', [
        ('backstep', 'Backstep', 'Dashes to a point and undoes recent damage.'),
        ('slow-hours', 'Slow Hours', 'Nearby foes lose time: cooldowns frozen, slowed, hurt.'),
        ('stilled-moment', 'Stilled Moment', 'Attacks may freeze the target and strike again.'),
        ('still-dome', 'Still Dome', 'A dome where everyone but him stands still in time.')]),
    'twigshade': ('Twigshade', 'Rogue. Unseen, strikes from behind and vanishes again.', [
        ('pollen-cloud', 'Pollen Cloud', 'A cloud that silences foes, slows them and makes them miss.'),
        ('twig-step', 'Twig Step', 'Blinks behind a unit and strikes it.'),
        ('flurry', 'Flurry', 'Vanishes and strikes random foes around him.'),
        ('stillness', 'Stillness', 'Always invisible. Backstabs deal bonus damage by agility.')]),
}

ARROW = {'projectile': 'effect.weapon.arrow', 'launchEffect': 'effect.weapons.thorn-flight',
         'impactEffect': 'effect.weapons.splinter-hit',
         'sounds': [{'sound': 'sound.combat.pierce', 'on': 'impact'}, {'sound': 'sound.combat.death-large', 'on': 'death'}]}
KIT = {
    'galedart': dict(body='unit.ants.royal-alchemist', base=[30, 0], speed=7.7,
                     combat={'range': 8.6, 'projectile': {'speed': 18},
                             'attack': {'windupTicks': 16, 'recoveryTicks': 12, 'rangeBuffer': 0.375}},
                     attributes={'primary': 'int', 'str': [18, 3.0], 'agi': [17, 1.4], 'int': [18, 3.6]},
                     presentation=ARROW,
                     ai={'snare-shot': {'preference': 'enemy', 'intervalTicks': 20},
                         'piercing-gust': {'preference': 'enemy', 'intervalTicks': 24},
                         'tailwind': {'preference': 'enemy', 'intervalTicks': 20, 'threatRadius': 10},
                         'hail-of-darts': {'preference': 'enemy', 'intervalTicks': 30}}),
    'moonleap': dict(body='unit.ants.royal-alchemist', base=[29, 0], speed=7.7,
                     combat={'range': 9.0, 'projectile': {'speed': 13},
                             'attack': {'windupTicks': 12, 'recoveryTicks': 14, 'rangeBuffer': 0.375}},
                     attributes={'primary': 'agi', 'str': [18, 2.2], 'agi': [20, 3.6], 'int': [22, 1.9]},
                     presentation=ARROW,
                     ai={'moonfall': {'preference': 'enemy', 'intervalTicks': 20},
                         'moon-arrow': {'preference': 'enemy', 'intervalTicks': 30},
                         'leap': {'preference': 'enemy', 'intervalTicks': 30, 'threatRadius': 12},
                         'night-veil': {'preference': 'enemy', 'intervalTicks': 40, 'threatRadius': 16}}),
    'duskreaper': dict(body='unit.ants.royal-alchemist', base=[18, 0], speed=8.1,
                       combat={'range': 7.1, 'projectile': {'speed': 17},
                               'attack': {'windupTicks': 20, 'recoveryTicks': 14, 'rangeBuffer': 0.375}},
                       attributes={'primary': 'agi', 'str': [19, 2.7], 'agi': [20, 3.5], 'int': [18, 2.2]},
                       presentation={'projectile': None, 'launchEffect': 'effect.neutral.violet-sporeling-bolt',
                                     'impactEffect': 'effect.neutral.violet-sporeling-burst'},
                       ai={'dusk-ring': {'preference': 'enemy', 'intervalTicks': 20},
                           'hymn-of-souls': {'preference': 'enemy', 'intervalTicks': 30}}),
    'nullfang': dict(body='unit.ants.marshal', base=[31, 0], speed=8.3,
                     combat={'attack': {'windupTicks': 12, 'recoveryTicks': 14, 'rangeBuffer': 0.3}},
                     attributes={'primary': 'agi', 'str': [21, 1.6], 'agi': [24, 2.8], 'int': [12, 1.8]},
                     ai={'skitter': {'intent': 'escape', 'preference': 'enemy', 'intervalTicks': 20},
                         'spellward': {'preference': 'enemy', 'intervalTicks': 20, 'threatRadius': 8},
                         'emptiness': {'preference': 'enemy', 'intervalTicks': 30}}),
    'still-hour': dict(body='unit.ants.marshal', base=[34, 1], speed=8.0,
                       combat={'attack': {'windupTicks': 20, 'recoveryTicks': 14, 'rangeBuffer': 0.3}},
                       attributes={'primary': 'agi', 'str': [24, 2.4], 'agi': [23, 3.0], 'int': [15, 1.5]},
                       ai={'backstep': {'preference': 'wounded-ally', 'intervalTicks': 20, 'threatRadius': 10},
                           'slow-hours': {'preference': 'enemy', 'intervalTicks': 20},
                           'still-dome': {'preference': 'enemy', 'intervalTicks': 40}}),
    'twigshade': dict(body='unit.ants.marshal', base=[32, 0], speed=8.5,
                      combat={'attack': {'windupTicks': 12, 'recoveryTicks': 14, 'rangeBuffer': 0.3}},
                      attributes={'primary': 'agi', 'str': [18, 2.4], 'agi': [18, 1.4], 'int': [14, 1.3]},
                      ai={'pollen-cloud': {'preference': 'enemy', 'intervalTicks': 20},
                          'twig-step': {'preference': 'enemy', 'intervalTicks': 20},
                          'flurry': {'preference': 'enemy', 'intervalTicks': 20, 'threatRadius': 6}}),
}
BUILDERS = {'galedart': galedart, 'moonleap': moonleap, 'duskreaper': duskreaper, 'nullfang': nullfang,
            'still-hour': still_hour, 'twigshade': twigshade}


def write(path, value):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'w') as f:
        json.dump(value, f, indent=2, ensure_ascii=False)
        f.write('\n')


def main():
    all_effects()
    for key in HEROES:
        docs = BUILDERS[key]()
        for d in docs:
            write(os.path.join(PACKAGE, 'abilities', 'heroes', key, d['id'].split('.')[-1] + '.json'), d)
        for (k, name), e in EFFECTS.items():
            if k == key:
                for g in e['graphs']:
                    for n in g['graph']['nodes']:
                        tex = (n.get('inputs') or {}).get('texture', '')
                        if tex.startswith('asset.effects.fx.asset.'):
                            n['inputs']['texture'] = tex[len('asset.effects.fx.'):]
                write(os.path.join(PACKAGE, 'effects', 'heroes', key, name + '.json'), e)
        name, line, abilities = TEXT[key]
        text = {f'unit.lanes.{key}.name': name, f'unit.lanes.{key}.description': line}
        for a, n, desc in abilities:
            text[f'ability.lanes.{key}.{a}.name'] = n
            text[f'ability.lanes.{key}.{a}.description'] = desc
        write(os.path.join(PACKAGE, 'text', 'en', f'hero-{key}.json'), text)
        kit = dict(KIT[key])
        kit['modelScale'] = 4.5
        kit['abilities'] = [d['id'] for d in docs]
        kit['ai'] = {f'ability.lanes.{key}.{a}': v for a, v in kit['ai'].items()}
        order = ['body', 'base', 'combat', 'speed', 'modelScale', 'attributes', 'abilities', 'ai', 'presentation']
        write(os.path.join(KITS, key + '.json'), {f: kit[f] for f in order if f in kit})
        print(key, len(docs), 'abilities', sum(1 for k in EFFECTS if k[0] == key), 'effects')


if __name__ == '__main__':
    main()
