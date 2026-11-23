"""Defense of the Forest's shop (D207): Dota 2's 7.42 items under the forest's own names.

`defense_of_the_forest_items.json` is the catalogue: every Dota item's name, line, icon subject
and parts in our flavour, by shop tab. `MECHANICS` below gives the items built so far their
numbers (Dota's: gold, stock, stats, cooldowns; distances at 70 Dota units a cell, time at 40
ticks a second) and their effects, as the item's own fields or as an ability it carries.
Attributes go to the script (`scripts/dotf/items.lua`, read by mission.lua).

`files(files, text)` adds the items, their abilities, texts and the script library to the
map's files; `wares()` gives the shops' wares.
"""

import json
import os
import re
import types

HERE = os.path.dirname(os.path.abspath(__file__))
CATALOGUE = json.load(open(os.path.join(HERE, 'defense_of_the_forest_items.json')))

R = 70.0   # Dota units a cell
T = 40     # ticks a second
MODEL = 'asset.models.props.neutral-loot-bundle'
ANIMATIONS = {'prepare': 'attack', 'release': 'attack', 'recover': 'idle', 'fallback': 'idle'}
UNLIMITED = (99, 40)   # stock and restock of a ware Dota never runs out of


def cells(units):
    return max(1, round(units / R))


def ticks(seconds):
    return round(seconds * T)


def spell(kind, cast, release, *, relations=('ally',), range_=0, radius=None, visible=True,
          mana=0, cooldown=0, prepare=0, recover=4, buildings=False, statuses=None, filter_=None):
    """An item ability: Dota's cast as ours."""
    targeting = {'kind': kind, 'relations': list(relations), 'allowSelf': kind == 'self',
                 'alive': True, 'visible': visible, 'range': range_, 'outOfRange': 'reject'}
    if radius:
        targeting['radius'] = radius
    if buildings:
        targeting['includeBuildings'] = True
    if filter_:
        targeting['filter'] = filter_
    out = {'activation': 'targeted', 'ranks': [{}], 'targeting': targeting,
           'cast': {'prepareTicks': prepare, 'recoverTicks': recover,
                    'cost': {'resource': 'mana', 'amount': mana, 'commit': 'release'},
                    'cooldown': {'ticks': ticks(cooldown), 'start': 'release', 'scope': 'ability'},
                    'cancelBeforeRelease': 'refund',
                    'revalidateAtRelease': ['caster', 'target', 'range', 'visibility', 'relationship']},
           'onRelease': release}
    if statuses:
        out['statuses'] = statuses
    return out


def passive(**fields):
    """An item passive: always on while the item is carried (D207)."""
    out = spell('self', 'passive', [])
    out['activation'] = 'passive'
    out['targeting']['relations'] = ['ally']
    out['cast']['recoverTicks'] = 0
    out.update(fields)
    return out


def own(status, **fields):
    """A passive status on the carrier alone: an aura whose status goes to its holder only."""
    return passive(aura={'radius': 1, 'meleeOnly': False}, onRelease=[
        dict({'op': 'status', 'id': status, 'target': 'caster', 'amount': 1, 'polarity': 'positive',
              'dispel': False}, **fields)])


def strikes(status, seconds, heroes=None, **fields):
    """A passive whose attacks put a status on what they hit (Dota's orbs)."""
    template = dict({'op': 'status', 'id': status, 'target': 'target', 'amount': ticks(seconds),
                     'polarity': 'negative', 'dispel': True}, **fields)
    bonus = {'status': status, 'amount': 0, 'manaCost': 0, 'weapon': 'any', 'blockedBySilence': False}
    if heroes is not None:
        bonus['filter'] = {'heroes': heroes}
    return passive(combatModifiers={'attackBonus': bonus}, statuses=[template])


def item(cost, *, dmg=0, arm=0, hp=0, mana=0, hpr=0, mpr=0, aspd=0, ms=0, ls=0, s=0, a=0, i=0, cdr=0,
         ev=0, mres=0, slt=0, rng=0, crng=0, area=0, crit=None, cleave=None, passives=(), **rest):
    """An item from Dota's stats: attack speed and movement speed in Dota's points (1 attack
    speed is 1%; movement speed against a 300 base), evasion and lifesteal in thousandths,
    attack and cast range in Dota units, area in thousandths (D212)."""
    out = dict(cost=cost, **rest)
    effect = dict(rest.get('effect', {}))
    if dmg:
        effect['damage'] = dmg
    if arm:
        effect['armor'] = arm
    if hp:
        effect['maxHp'] = hp
    if effect:
        out['effect'] = effect
    mods = dict(rest.get('mods', {}))
    for key, value in (('maxMana', mana), ('healthRegenPerSecond', hpr), ('manaRegenPerSecond', mpr),
                       ('attackSpeedPermille', aspd * 10), ('moveSpeedPermille', round(ms * 10 / 3)),
                       ('lifestealPermille', ls), ('cooldownReductionPermille', cdr),
                       ('spellLifestealPermille', slt), ('areaPermille', area)):
        if value:
            mods[key] = value
    for key, units in (('attackRange', rng), ('castRange', crng)):
        if units:
            mods[key] = round(units / R, 2)
    if mods:
        out['mods'] = mods
    if s or a or i:
        out['attrs'] = (s, a, i)
    passives = list(passives)
    combat = {}
    if ev:
        combat['evasionPermille'] = ev
    if crit:
        combat['critical'] = {'chancePermille': crit[0], 'multiplierPermille': crit[1]}
    if cleave:
        combat['cleave'] = {'damagePermille': cleave[0], 'radius': cleave[1], 'arcDegrees': 120,
                            'maxTargets': 8}
    if combat:
        passives.append(passive(combatModifiers=combat))
    if mres:
        passives.append(own('resisting', damageTakenPermille={'spell': 1000 - mres}))
    if passives:
        out['passives'] = passives
    return out


def aura(radius, target='allies', **mods):
    """An item's aura (D198): `mods` for every ally (or enemy) within `radius` Dota units."""
    return {'aura': {'radius': cells(radius), 'target': target, 'modifiers': mods}}


def bash(chance, seconds, damage, cooldown):
    """Attacks that now and then stun (Dota's bash)."""
    return passive(triggers=[{'id': 'bash', 'event': 'weaponHit', 'chancePermille': chance,
                              'cooldownTicks': ticks(cooldown), 'operations': [
        {'op': 'damage', 'target': 'target', 'amount': damage, 'damageType': 'spell'},
        {'op': 'status', 'target': 'target', 'id': 'bashed', 'amount': ticks(seconds),
         'polarity': 'negative', 'dispel': False, 'stun': True}]}])


def pulse(radius, damage, every=1.0):
    """Burns enemies around the carrier now and then (Dota's Radiance)."""
    return passive(triggers=[{'id': 'burn', 'event': 'interval', 'intervalTicks': ticks(every), 'operations': [
        {'op': 'damage', 'target': 'target', 'query': {'center': 'caster', 'radius': cells(radius),
                                                        'relations': ['enemy'], 'maxTargets': 32},
         'amount': damage, 'damageType': 'spell'}]}])


def leap(range_, *more, cooldown=15):
    """Fleaspring's leap, then what a stronger one adds."""
    return spell('point', 'leap', [
        {'op': 'teleport', 'target': 'caster', 'amount': 0, 'destination': 'point', 'preserveOffset': False},
        *more], range_=cells(range_), radius=1, visible=False, cooldown=cooldown)


def on(target, status, seconds, **fields):
    """A status for a unit-targeted item use."""
    return dict({'op': 'status', 'id': status, 'target': target, 'amount': ticks(seconds),
                 'polarity': 'negative', 'dispel': True}, **fields)


def allies(radius):
    return {'center': 'caster', 'radius': cells(radius), 'relations': ['ally'], 'allowSelf': True, 'maxTargets': 12}


def mark(status, target='caster'):
    """A moment's harmless status: what an item's use leaves when the map's script does its work."""
    return {'op': 'status', 'id': status, 'target': target, 'amount': 1, 'polarity': 'positive',
            'dispel': False}


def mana_burn(amount):
    """Attacks burn the target's mana and deal as much damage (Dota's Diffusal)."""
    return passive(triggers=[{'id': 'mana-sip', 'event': 'weaponHit', 'operations': [
        {'op': 'drain', 'target': 'target', 'amount': amount, 'resource': 'mana', 'restoreCaster': False,
         'damageType': 'spell', 'damagePerDrainedPermille': 1000}]}])


def now_and_then(name, cooldown, *operations, melee=False):
    """An attack that now and then does more (Dota's Echo Sabre and Witch Blade)."""
    trigger = {'id': name, 'event': 'weaponHit', 'cooldownTicks': ticks(cooldown), 'operations': list(operations)}
    if melee:
        trigger.update(event='weaponRelease', weapon='melee')
    return passive(triggers=[trigger])


def soulmist(heal, burn, cooldown):
    """Heals an ally or burns an enemy over time (Dota's Urn)."""
    return spell('unit', 'soulmist', [{
        'op': 'branch', 'condition': {'kind': 'relation', 'of': 'target', 'to': 'caster', 'is': 'ally'},
        'then': [{'op': 'status', 'id': 'soothed', 'target': 'target', 'amount': ticks(8),
                  'polarity': 'positive', 'dispel': True, 'modifiers': {'healthRegenPerSecond': heal}}],
        'else': [on('target', 'soulburn', 8, periodic={'intervalTicks': T, 'damage': burn, 'damageType': 'spell'})]}],
        relations=('ally', 'enemy'), range_=cells(750), cooldown=cooldown)


def comet(damage, burn, cooldown):
    """A comet called down after a long cast: it stuns and burns (Dota's Meteor Hammer)."""
    return spell('point', 'starfall', [
        {'op': 'damage', 'target': 'target', 'amount': damage, 'damageType': 'spell'},
        on('target', 'starstruck', 1.5, stun=True),
        on('target', 'starburnt', 6, periodic={'intervalTicks': T, 'damage': burn, 'damageType': 'spell'})],
        relations=('enemy',), range_=cells(600), radius=cells(315), mana=100, cooldown=cooldown,
        prepare=ticks(2.5))


def regen(status, seconds, breaks=True, **mods):
    """A self status of regeneration that ends when its holder is hurt (Dota's salves)."""
    s = {'op': 'status', 'id': status, 'target': 'caster', 'amount': ticks(seconds),
         'polarity': 'positive', 'dispel': True, 'modifiers': mods}
    if breaks:
        s['breakOnDamage'] = True
    return s


def sparks(most):
    """Charges an enemy's spell near gives (D213): none to start, `most` at most, all spent
    at once."""
    return {'charges': 0, 'maxCharges': most, 'spendAllCharges': True}


def release_sparks(onto):
    """15 health and mana a charge (Dota's Magic Stick)."""
    scale = {'source': 'item', 'stat': 'charges', 'permille': 15000}
    return [{'op': 'heal', 'target': onto, 'amount': 0, 'scale': scale},
            {'op': 'mana', 'target': onto, 'amount': 0, 'scale': scale}]


# A charge whenever an enemy hero casts within 1200 Dota units (D213).
GATHER = passive(triggers=[{'id': 'gather', 'event': 'nearbyCast', 'radius': cells(1200), 'operations': [
    {'op': 'itemCharges', 'target': 'caster', 'amount': 1}]}])
# A charge whenever an enemy hero dies within 1400 Dota units (the urns).
SOULS = passive(triggers=[{'id': 'souls', 'event': 'nearbyDeath', 'radius': cells(1400), 'operations': [
    {'op': 'itemCharges', 'target': 'caster', 'amount': 1}]}])

# Dota key → our numbers and effects.
#   cost, stock (most, restock seconds; default unlimited), kind, attrs (str, agi, int),
#   mods (item modifiers while carried), effect (extra itemEffect fields), ability (its use),
#   passives (always-on abilities while carried).
MECHANICS = {
    # Supplies
    'tpscroll': dict(cost=100, kind='consumable', effect={'charges': 1},
                     ability=spell('unit', 'homeward', [
                         {'op': 'teleport', 'target': 'caster', 'amount': 8, 'destination': 'target',
                          'preserveOffset': False}],
                         range_=4096, buildings=True, filter_={'buildings': True}, mana=75,
                         cooldown=80, prepare=ticks(3))),
    'clarity': dict(cost=60, stock=(5, 120), kind='consumable',
                    ability=spell('self', 'steep', [regen('steep', 25, manaRegenPerSecond=6)])),
    'faerie_fire': dict(cost=65, kind='consumable', mods={'damage': 2}, effect={'heal': 85}),
    'smoke_of_deceit': dict(cost=50, stock=(4, 330), kind='consumable',
                            ability=spell('self', 'shroud', [
                                {'op': 'status', 'id': 'shroud', 'target': 'target',
                                 'query': {'center': 'caster', 'radius': cells(1200), 'relations': ['ally'],
                                           'allowSelf': True, 'maxTargets': 12},
                                 'filter': {'heroes': True}, 'amount': ticks(50), 'polarity': 'positive',
                                 'modifiers': {'moveSpeedPermille': 250},
                                 'concealment': {'fadeTicks': 0, 'breakOnAttack': True, 'breakOnCast': True}}])),
    'ward_observer': dict(cost=0, stock=(4, 135), kind='consumable',
                          ability=spell('point', 'plant', [
                              {'op': 'vision', 'id': 'watcher', 'target': 'point', 'amount': ticks(360),
                               'radius': cells(1600), 'ignoreTerrain': False, 'detectInvisible': False,
                               'endsWithCaster': False}],
                              range_=cells(500), radius=1, visible=False, cooldown=1)),
    'ward_sentry': dict(cost=50, stock=(8, 70), kind='consumable',
                        ability=spell('point', 'perch', [
                            {'op': 'vision', 'id': 'vigil', 'target': 'point', 'amount': ticks(420),
                             'radius': cells(1050), 'ignoreTerrain': False, 'detectInvisible': True,
                             'endsWithCaster': False}],
                            range_=cells(500), radius=1, visible=False, cooldown=1)),
    'enchanted_mango': dict(cost=65, stock=(4, 120), kind='consumable', mods={'healthRegenPerSecond': 0.4},
                            effect={'active': {'cooldownTicks': 0, 'target': 'self', 'radius': 0, 'mana': 100}}),
    'flask': dict(cost=100, stock=(5, 120), kind='consumable',
                  ability=spell('self', 'soothe', [regen('soothe', 13, healthRegenPerSecond=30)])),
    'tango': dict(cost=90, stock=(10, 120), kind='consumable', effect={'charges': 3},
                  ability=spell('self', 'graze', [regen('graze', 16, breaks=False, healthRegenPerSecond=7)])),
    'blood_grenade': dict(cost=50, stock=(3, 150), kind='consumable', mods={'maxHp': 50},
                          ability=spell('point', 'hurl', [
                              {'op': 'damage', 'target': 'target', 'amount': 50, 'damageType': 'spell'},
                              {'op': 'status', 'id': 'bled', 'target': 'target', 'amount': ticks(5),
                               'polarity': 'negative', 'dispel': True, 'modifiers': {'moveSpeedPermille': -150},
                               'periodic': {'intervalTicks': T, 'damage': 15, 'damageType': 'spell'}}],
                              relations=('enemy',), range_=cells(900), radius=cells(300), visible=False,
                              cooldown=10)),
    'dust': dict(cost=80, kind='consumable',
                 ability=spell('self', 'unmask', [
                     {'op': 'status', 'id': 'eyes', 'target': 'caster', 'amount': ticks(12),
                      'polarity': 'positive', 'detectionRadius': cells(1050)},
                     {'op': 'status', 'id': 'dusted', 'target': 'target',
                      'query': {'center': 'caster', 'radius': cells(1050), 'relations': ['enemy'], 'maxTargets': 32},
                      'filter': {'heroes': True}, 'amount': ticks(12), 'polarity': 'negative', 'dispel': True,
                      'modifiers': {'moveSpeedPermille': -200}}], cooldown=30)),
    # Attributes
    'branches': dict(cost=55, attrs=(1, 1, 1)),
    'gauntlets': dict(cost=140, attrs=(3, 0, 0)),
    'slippers': dict(cost=140, attrs=(0, 3, 0)),
    'mantle': dict(cost=140, attrs=(0, 0, 3)),
    'circlet': dict(cost=155, attrs=(2, 2, 2)),
    'belt_of_strength': dict(cost=450, attrs=(6, 0, 0)),
    'boots_of_elves': dict(cost=450, attrs=(0, 6, 0)),
    'robe': dict(cost=450, attrs=(0, 0, 6)),
    'crown': dict(cost=450, attrs=(4, 4, 4)),
    'ogre_axe': dict(cost=1000, attrs=(10, 0, 0)),
    'blade_of_alacrity': dict(cost=1000, attrs=(0, 10, 0)),
    'staff_of_wizardry': dict(cost=1000, attrs=(0, 0, 10)),
    'diadem': dict(cost=1000, attrs=(6, 6, 6)),
    'ghost': dict(cost=1500, attrs=(5, 5, 5),
                  ability=spell('self', 'hollow', [
                      {'op': 'status', 'id': 'hollow', 'target': 'caster', 'amount': ticks(4),
                       'polarity': 'positive', 'ethereal': True, 'damageTakenPermille': {'spell': 1300}}],
                      cooldown=22)),
    # Gear
    'quelling_blade': dict(cost=100, passives=[passive(combatModifiers={'attackBonus': {
        'amount': 8, 'manaCost': 0, 'weapon': 'any', 'blockedBySilence': False,
        'filter': {'heroes': False, 'buildings': False}}})]),
    'ring_of_protection': dict(cost=175, effect={'armor': 2}),
    'blades_of_attack': dict(cost=450, effect={'damage': 9}),
    'orb_of_frost': dict(cost=250, passives=[strikes('chilled', 1.5, modifiers={'moveSpeedPermille': -120})]),
    'gloves': dict(cost=450, mods={'attackSpeedPermille': 200}),
    'chainmail': dict(cost=550, effect={'armor': 4}),
    'broadsword': dict(cost=1000, effect={'damage': 18}),
    'blight_stone': dict(cost=300, passives=[strikes('etched', 8, modifiers={'armor': -2})]),
    'quarterstaff': dict(cost=875, effect={'damage': 10}, mods={'attackSpeedPermille': 100}),
    'splintmail': dict(cost=950, effect={'armor': 7}),
    'claymore': dict(cost=1350, effect={'damage': 20}),
    'orb_of_venom': dict(cost=275, passives=[strikes(
        'envenomed', 3, heroes=True, modifiers={'moveSpeedPermille': -100},
        periodic={'intervalTicks': T, 'damage': 3, 'damageType': 'spell'})]),
    'blitz_knuckles': dict(cost=1000, mods={'attackSpeedPermille': 350}),
    'helm_of_iron_will': dict(cost=975, effect={'armor': 6}, mods={'healthRegenPerSecond': 5}),
    'mithril_hammer': dict(cost=1600, effect={'damage': 24}),
    # Trinkets
    'ring_of_regen': dict(cost=175, mods={'healthRegenPerSecond': 1.25}),
    'sobi_mask': dict(cost=175, mods={'manaRegenPerSecond': 1.1}),
    'wind_lace': dict(cost=250, mods={'moveSpeedPermille': 65}),
    'fluffy_hat': dict(cost=250, effect={'maxHp': 125}),
    'wizard_hat': dict(cost=450, mods={'maxMana': 150}),
    'boots': dict(cost=500, mods={'moveSpeedPermille': 150}),
    'shawl': dict(cost=500, passives=[own('warded', damageTakenPermille={'spell': 880})]),
    'shadow_amulet': dict(cost=1000, ability=spell('unit', 'dim', [
        {'op': 'status', 'id': 'dim', 'target': 'target', 'amount': ticks(10), 'polarity': 'positive',
         'concealment': {'fadeTicks': 50, 'breakOnAttack': True, 'breakOnCast': True}}],
        filter_={'heroes': True}, range_=cells(600), cooldown=12)),
    'gem': dict(cost=900, stock=(1, 300), passives=[own('truesight', detectionRadius=cells(900))]),
    'lifesteal': dict(cost=900, mods={'lifestealPermille': 100}),
    'cloak': dict(cost=800, passives=[own('cloaked', damageTakenPermille={'spell': 850})]),
    'blink': dict(cost=2250, ability=leap(1200)),
    'voodoo_mask': item(700, slt=100),
    # Hidden Hollow
    'ring_of_health': item(700, hpr=6.5),
    'void_stone': item(700, mpr=2.25),
    'talisman_of_evasion': item(1300, ev=150),
    'platemail': item(1400, arm=10),
    'ring_of_tarrasque': item(1800, hpr=12),
    'tiara_of_selemene': item(1800, mpr=4),
    'hyperstone': item(2000, aspd=60),
    'demon_edge': item(2200, dmg=40),
    'vitality_booster': item(1000, hp=250),
    'energy_booster': item(800, mana=250),
    'point_booster': item(1500, hp=175, mana=175),
    'relic': item(3800, dmg=60),
    'reaver': item(2800, s=25),
    'eagle': item(2800, a=25),
    'mystic_staff': item(2800, i=25),
    'ultimate_orb': item(2800, s=10, a=10, i=10),
    # Charms
    'bracer': item(505, s=5, a=2, i=2, hpr=0.75),
    'wraith_band': item(505, s=2, a=5, i=2, aspd=5, arm=1),
    'null_talisman': item(505, s=2, a=2, i=5, mpr=0.5),
    'soul_ring': item(805, s=6, arm=2, ability=spell('self', 'bloodprice', [
        {'op': 'damage', 'target': 'caster', 'amount': 170, 'damageType': 'spell'},
        {'op': 'mana', 'target': 'caster', 'amount': 150}], cooldown=25)),
    'orb_of_corrosion': item(975, a=6, passives=[strikes(
        'corroded', 3, modifiers={'armor': -2, 'moveSpeedPermille': -120},
        periodic={'intervalTicks': T, 'damage': 3, 'damageType': 'spell'})]),
    'phase_boots': item(1500, ms=45, arm=4, dmg=9, ability=spell('self', 'drift', [
        {'op': 'status', 'id': 'drift', 'target': 'caster', 'amount': ticks(3), 'polarity': 'positive',
         'modifiers': {'moveSpeedPermille': 200}}], cooldown=8)),
    'falcon_blade': item(1125, dmg=14, hp=175, mpr=1.8),
    'pers': item(1400, hpr=6.5, mpr=2.25),
    'oblivion_staff': item(1625, i=6, aspd=35, mpr=1.1),
    'travel_boots': item(2500, ms=100, ability=spell('unit', 'wayfare', [
        {'op': 'teleport', 'target': 'caster', 'amount': 8, 'destination': 'target', 'preserveOffset': False}],
        range_=4096, buildings=True, filter_={'heroes': False}, cooldown=45, prepare=ticks(3))),
    'mask_of_madness': item(1775, dmg=10, aspd=10, ls=150, ability=spell('self', 'rampage', [
        {'op': 'status', 'id': 'rampage', 'target': 'caster', 'amount': ticks(6), 'polarity': 'positive',
         'modifiers': {'attackSpeedPermille': 1100, 'moveSpeedPermille': 100, 'armor': -8}}], cooldown=16)),
    'moon_shard': item(4000, aspd=140),
    # Hearth
    'ring_of_basilius': item(425, **aura(1200, manaRegenPerSecond=1.0)),
    'headdress': item(425, **aura(1200, healthRegenPerSecond=2.5)),
    'tranquil_boots': item(925, ms=65, hpr=1.25),
    'arcane_boots': item(1400, ms=45, mana=150, **aura(1200, manaRegenPerSecond=1.0),
                         ability=spell('self', 'wellspring', [
                             {'op': 'mana', 'target': 'target', 'query': allies(1200), 'amount': 175}],
                             cooldown=55)),
    'mekansm': item(1775, arm=4, **aura(1200, healthRegenPerSecond=2.5), ability=spell('self', 'toll', [
        {'op': 'heal', 'target': 'target', 'query': allies(1200), 'amount': 275}], mana=100, cooldown=65)),
    'ancient_janggo': item(1550, s=6, ms=20, **aura(1200, healthRegenPerSecond=2.5),
                           ability=spell('self', 'drumroll', [
                               {'op': 'status', 'id': 'drumroll', 'target': 'target', 'query': allies(1200),
                                'amount': ticks(6), 'polarity': 'positive', 'dispel': True,
                                'modifiers': {'attackSpeedPermille': 450, 'moveSpeedPermille': 130}}],
                               cooldown=30)),
    'guardian_greaves': item(5050, ms=45, mana=150, arm=4, **aura(1200, healthRegenPerSecond=3.5),
                             ability=spell('self', 'succour', [
                                 {'op': 'dispel', 'target': 'caster', 'amount': 0, 'damageType': 'spell',
                                  'polarity': 'negative'},
                                 {'op': 'heal', 'target': 'target', 'query': allies(1200), 'amount': 300},
                                 {'op': 'mana', 'target': 'target', 'query': allies(1200), 'amount': 200}],
                                 cooldown=40)),
    'boots_of_bearing': item(4275, s=6, ms=85, hpr=13.25, **aura(1200, healthRegenPerSecond=2.5),
                             ability=spell('self', 'drumroll', [
                                 {'op': 'status', 'id': 'drumroll', 'target': 'target', 'query': allies(1200),
                                  'amount': ticks(6), 'polarity': 'positive', 'dispel': True,
                                  'modifiers': {'attackSpeedPermille': 500, 'moveSpeedPermille': 200}}],
                                 cooldown=30)),
    'glimmer_cape': item(1950, mres=120, ability=spell('unit', 'vanish', [
        {'op': 'status', 'id': 'vanish', 'target': 'target', 'amount': ticks(5), 'polarity': 'positive',
         'damageTakenPermille': {'spell': 500},
         'concealment': {'fadeTicks': 20, 'breakOnAttack': True, 'breakOnCast': True}}],
        filter_={'heroes': True}, range_=cells(600), cooldown=14)),
    'pipe': item(3725, hpr=12, mres=150, **aura(1200, healthRegenPerSecond=2.0), ability=spell('self', 'hazeguard', [
        {'op': 'status', 'id': 'hazeguard', 'target': 'target', 'query': allies(1200), 'amount': ticks(12),
         'polarity': 'positive', 'shield': 400}], mana=100, cooldown=60)),
    # Sorcery
    'rod_of_atos': item(2250, i=10, hp=250, ability=spell('unit', 'snare', [
        on('target', 'snared', 2, modifiers={'rooted': True})],
        relations=('enemy',), range_=cells(1100), mana=50, cooldown=18)),
    'cyclone': item(2725, i=10, mpr=2.25, ms=20, ability=spell('unit', 'twister', [
        on('target', 'twister', 2.5, stun=True, modifiers={'invulnerable': True})],
        relations=('enemy', 'ally'), range_=cells(575), mana=175, cooldown=23)),
    'wind_waker': item(6825, i=35, mpr=2.25, ms=20, ability=spell('unit', 'twister', [
        on('target', 'twister', 2.5, stun=True, modifiers={'invulnerable': True})],
        relations=('enemy', 'ally'), range_=cells(550), mana=175, cooldown=13)),
    'dagon': item(2700, hp=175, mana=325, s=4, a=4, i=4, ability=spell('unit', 'ember', [
        {'op': 'damage', 'target': 'target', 'amount': 400, 'damageType': 'spell'}],
        relations=('enemy',), range_=cells(700), mana=120, cooldown=35)),
    'orchid': item(3275, i=6, dmg=20, aspd=35, mpr=1.1, ability=spell('unit', 'hush', [
        on('target', 'hushed', 5, silence=True)], relations=('enemy',), range_=cells(900), mana=100, cooldown=18)),
    'bloodthorn': item(6275, i=12, dmg=20, aspd=70, mpr=2.2, crit=(200, 1500), ability=spell('unit', 'hush', [
        on('target', 'hushed', 5, silence=True)], relations=('enemy',), range_=cells(900), mana=100, cooldown=15)),
    'soul_booster': item(3000, hp=425, mana=425),
    'octarine_core': item(5275, hp=425, mana=425, mpr=4, cdr=250),
    'refresher': item(5000, hpr=12, mpr=4, effect={'active': {
        'cooldownTicks': ticks(180), 'target': 'self', 'radius': 0, 'reduceAbilityCooldownTicks': 100000}}),
    'ethereal_blade': item(4650, s=15, a=15, i=15, ability=spell('unit', 'wisp-blast', [
        on('target', 'wisped', 4, ethereal=True, damageTakenPermille={'spell': 1400},
           modifiers={'moveSpeedPermille': -400}),
        {'op': 'damage', 'target': 'target', 'amount': 150, 'damageType': 'spell'}],
        relations=('enemy', 'ally'), range_=cells(800), mana=100, cooldown=20)),
    'sheepstick': item(5200, i=35, mpr=4, ability=spell('unit', 'shrink', [
        on('target', 'shrunk', 3.5, silence=True, disarm=True, modifiers={'moveSpeedPermille': -500})],
        relations=('enemy',), range_=cells(800), mana=250, cooldown=20)),
    # Shells
    'buckler': item(375, arm=2, **aura(1200, armor=2)),
    'pavise': item(1400, arm=2, hp=125, mana=150, ability=spell('unit', 'shelter', [
        {'op': 'status', 'id': 'shelter', 'target': 'target', 'amount': ticks(8), 'polarity': 'positive',
         'shield': 300}], range_=cells(1000), mana=75, cooldown=18)),
    'vladmir': item(2450, **aura(1200, lifestealPermille=150, damagePermille=150, manaRegenPerSecond=1.75, armor=3)),
    'solar_crest': item(2625, arm=6, hp=125, mana=150, ms=20, ability=spell('unit', 'sunlit', [
        {'op': 'status', 'id': 'sunlit', 'target': 'target', 'amount': ticks(8), 'polarity': 'positive',
         'shield': 300, 'modifiers': {'armor': 5, 'attackSpeedPermille': 400, 'moveSpeedPermille': 100}}],
        range_=cells(1000), mana=75, cooldown=18)),
    'blade_mail': item(2300, dmg=18, arm=7, ability=spell('self', 'backlash', [
        {'op': 'status', 'id': 'backlash', 'target': 'caster', 'amount': ticks(4.5), 'polarity': 'positive',
         'modifiers': {'meleeReflectionPermille': 1000}}], mana=25, cooldown=25)),
    'helm_of_the_dominator': item(2000, arm=6, hpr=5, s=4, a=4, i=4, ability=spell('unit', 'enthrall', [
        {'op': 'convert', 'target': 'target', 'amount': 1}],
        relations=('enemy',), filter_={'heroes': False}, range_=cells(700), cooldown=45)),
    'black_king_bar': item(4050, dmg=24, s=10, ability=spell('self', 'unbowed', [
        {'op': 'status', 'id': 'unbowed', 'target': 'caster', 'amount': ticks(6), 'polarity': 'positive',
         'spellImmunity': 'hostile'}], cooldown=75)),
    'assault': item(5125, arm=12, aspd=60, **aura(1200, attackSpeedPermille=300, armor=5),
                    passives=[passive(aura={'radius': cells(1200), 'meleeOnly': False},
                                      targeting={'kind': 'self', 'relations': ['enemy'], 'allowSelf': False,
                                                 'alive': True, 'visible': True, 'range': 0,
                                                 'outOfRange': 'reject'},
                                      onRelease=[{'op': 'status', 'id': 'onslaught', 'target': 'target',
                                                  'amount': 1, 'polarity': 'negative', 'dispel': False,
                                                  'modifiers': {'armor': -5}}])]),
    'heart': item(5000, s=25, hpr=12),
    # Stingers
    'lesser_crit': item(1950, dmg=29, crit=(300, 1600)),
    'basher': item(2700, dmg=24, s=6, passives=[bash(250, 1.5, 70, 2.3)]),
    'maelstrom': item(2950, dmg=24, aspd=20, effect={'onHit': {
        'every': 4, 'radius': cells(650), 'targets': 4, 'damage': 120, 'damageType': 'spell'}}),
    'invis_sword': item(2900, dmg=20, aspd=35, ability=spell('self', 'unseen', [
        {'op': 'status', 'id': 'unseen', 'target': 'caster', 'amount': ticks(14), 'polarity': 'positive',
         'modifiers': {'moveSpeedPermille': 200},
         'concealment': {'fadeTicks': 12, 'breakOnAttack': True, 'breakOnCast': False, 'attackBonus': 175}}],
        mana=75, cooldown=25)),
    'greater_crit': item(5000, dmg=69, crit=(300, 2250)),
    'abyssal_blade': item(6250, dmg=24, s=16, a=10, passives=[bash(250, 1.5, 70, 2.3)],
                          ability=spell('unit', 'crush', [on('target', 'crushed', 2, stun=True)],
                                        relations=('enemy',), range_=cells(150), mana=75, cooldown=35)),
    'mjollnir': item(5450, dmg=24, aspd=80, effect={'onHit': {
        'every': 3, 'radius': cells(650), 'targets': 6, 'damage': 160, 'damageType': 'spell'}}),
    'silver_edge': item(5950, dmg=60, aspd=35, ability=spell('self', 'unseen', [
        {'op': 'status', 'id': 'unseen', 'target': 'caster', 'amount': ticks(14), 'polarity': 'positive',
         'modifiers': {'moveSpeedPermille': 250},
         'concealment': {'fadeTicks': 12, 'breakOnAttack': True, 'breakOnCast': False, 'attackBonus': 250}}],
        mana=75, cooldown=20)),
    'heavens_halberd': item(3200, s=10, arm=6, hpr=5, ability=spell('unit', 'unarm', [
        on('target', 'unarmed', 3, disarm=True)], relations=('enemy',), range_=cells(650), mana=100,
        cooldown=18)),
    'desolator': item(3500, dmg=48, passives=[strikes('melted', 7, modifiers={'armor': -6})]),
    'bfury': item(4100, dmg=36, hpr=6.5, mpr=2.25, cleave=(700, cells(650)), passives=[
        passive(combatModifiers={'attackBonus': {
            'amount': 8, 'manaCost': 0, 'weapon': 'any', 'blockedBySilence': False,
            'filter': {'heroes': False, 'buildings': False}}})]),
    'nullifier': item(5175, dmg=60, arm=7, ability=spell('unit', 'unravel', [
        {'op': 'dispel', 'target': 'target', 'amount': 0, 'damageType': 'spell', 'polarity': 'positive'}],
        relations=('enemy',), range_=cells(900), mana=75, cooldown=15)),
    'radiance': item(5100, dmg=60, ev=150, passives=[pulse(700, 60)]),
    'monkey_king_bar': item(4975, dmg=50, aspd=45, passives=[passive(triggers=[{
        'id': 'unerring', 'event': 'weaponHit', 'chancePermille': 700, 'operations': [
            {'op': 'damage', 'target': 'target', 'amount': 70, 'damageType': 'spell'}]}])]),
    'satanic': item(5050, s=25, dmg=20, ls=250, ability=spell('self', 'bloodrage', [
        {'op': 'status', 'id': 'bloodrage', 'target': 'caster', 'amount': ticks(6), 'polarity': 'positive',
         'modifiers': {'lifestealPermille': 1750}}], cooldown=30)),
    'butterfly': item(5450, a=25, dmg=10, aspd=10, ev=350),
    'rapier': item(6000, dmg=330),
    # Relics
    'sange': item(2050, s=16, hpr=2),
    'yasha': item(2050, a=16, aspd=12, ms=24),
    'kaya': item(2050, i=16, mpr=1),
    'dragon_lance': item(1900, a=13, s=6, rng=150),
    'kaya_and_sange': item(4100, s=16, i=16, hpr=2, mpr=1),
    'sange_and_yasha': item(4100, s=16, a=16, hpr=2, aspd=12, ms=24),
    'yasha_and_kaya': item(4100, a=16, i=16, mpr=1, aspd=12, ms=24),
    'overwhelming_blink': item(6800, s=25, ability=leap(
        1200, {'op': 'damage', 'target': 'target', 'query': {'center': 'caster', 'radius': cells(400),
                                                              'relations': ['enemy'], 'maxTargets': 16},
               'amount': 200, 'damageType': 'spell'},
        {'op': 'status', 'id': 'crashed', 'target': 'target', 'query': {
            'center': 'caster', 'radius': cells(400), 'relations': ['enemy'], 'maxTargets': 16},
         'amount': ticks(5), 'polarity': 'negative', 'dispel': True, 'modifiers': {'moveSpeedPermille': -500}})),
    'swift_blink': item(6800, a=25, ability=leap(1200, {
        'op': 'status', 'id': 'swift', 'target': 'caster', 'amount': ticks(6), 'polarity': 'positive',
        'dispel': True, 'modifiers': {'moveSpeedPermille': 400, 'attackSpeedPermille': 400}})),
    'arcane_blink': item(6800, i=25, ability=leap(
        1400, {'op': 'heal', 'target': 'caster', 'amount': 150},
        {'op': 'mana', 'target': 'caster', 'amount': 150}, cooldown=8)),
    'skadi': item(5300, s=20, a=20, i=20, hp=220, mana=220,
                  passives=[strikes('frostbitten', 2.5, modifiers={'moveSpeedPermille': -200,
                                                                  'attackSpeedPermille': -200})]),
    # Upgrades
    'travel_boots_2': item(4500, ms=120, ability=spell('unit', 'wayfare', [
        {'op': 'teleport', 'target': 'caster', 'amount': 8, 'destination': 'target', 'preserveOffset': False}],
        range_=4096, buildings=True, cooldown=40, prepare=ticks(2))),
}

# Dagon's upgrades: each level a recipe more, a stronger burst.
for level, damage in ((2, 500), (3, 600), (4, 700), (5, 800)):
    MECHANICS[f'dagon_{level}'] = item(2700 + 1250 * (level - 1), hp=175, mana=325, s=4 + 2 * (level - 1),
                                       a=4 + 2 * (level - 1), i=4 + 2 * (level - 1), ability=spell(
        'unit', 'ember', [{'op': 'damage', 'target': 'target', 'amount': damage, 'damageType': 'spell'}],
        relations=('enemy',), range_=cells(700 + 50 * (level - 1)), mana=120, cooldown=35 - 2 * level))

MECHANICS.update({
    # Spell lifesteal (D209)
    'veil_of_discord': item(1725, i=6, hp=125, slt=100, ability=spell('point', 'frailty', [
        on('target', 'frail', 16, filter={'heroes': True}, damageTakenPermille={'spell': 1180})],
        relations=('enemy',), range_=cells(1200), radius=cells(600), visible=False, cooldown=22)),
    'bloodstone': item(5900, i=6, hp=550, mana=425, slt=200, ability=spell('self', 'crimson-pact', [
        {'op': 'status', 'id': 'crimson', 'target': 'caster', 'amount': ticks(4), 'polarity': 'positive',
         'modifiers': {'spellLifestealPermille': 1000}}], cooldown=30)),
    'ristuls_devotion': item(3400, arm=7, slt=100, **aura(1200, lifestealPermille=150, spellLifestealPermille=150,
                                                          damagePermille=150, manaRegenPerSecond=1.75, armor=3)),
    # Mana burn, poison, echoes, the hook
    'diffusal_blade': item(2500, a=10, i=6, passives=[mana_burn(40)], ability=spell('unit', 'mire', [
        on('target', 'mired', 3, modifiers={'moveSpeedPermille': -500})],
        relations=('enemy',), range_=cells(600), cooldown=15)),
    'disperser': item(6100, a=35, i=6, passives=[mana_burn(50)], ability=spell('unit', 'cleanse', [{
        'op': 'branch', 'condition': {'kind': 'relation', 'of': 'target', 'to': 'caster', 'is': 'ally'},
        'then': [{'op': 'dispel', 'target': 'target', 'amount': 0, 'damageType': 'spell', 'polarity': 'negative'},
                 {'op': 'status', 'id': 'cleansed', 'target': 'target', 'amount': ticks(4), 'polarity': 'positive',
                  'dispel': True, 'modifiers': {'moveSpeedPermille': 300}}],
        'else': [{'op': 'dispel', 'target': 'target', 'amount': 0, 'damageType': 'spell', 'polarity': 'positive'},
                 on('target', 'mired', 4, modifiers={'moveSpeedPermille': -800})]}],
        relations=('ally', 'enemy'), range_=cells(600), cooldown=15)),
    'witch_blade': item(2600, i=6, aspd=35, mpr=1.1, arm=4, passives=[now_and_then(
        'widows-kiss', 9, on('target', 'widowed', 4, modifiers={'moveSpeedPermille': -250},
                             periodic={'intervalTicks': T, 'damage': 30, 'damageType': 'spell'}))]),
    'devastator': item(6600, i=31, aspd=35, mpr=1.1, arm=4, passives=[
        now_and_then('widows-kiss', 6, on('target', 'widowed', 5, modifiers={'moveSpeedPermille': -300},
                                          periodic={'intervalTicks': T, 'damage': 50, 'damageType': 'spell'})),
        strikes('rotting', 4, damageTakenPermille={'spell': 1120})]),
    'echo_sabre': item(0, s=10, dmg=18, mpr=2.25, passives=[now_and_then(
        'twinstrike', 6, {'op': 'damage', 'target': 'target', 'amount': 40, 'damageType': 'melee'},
        on('target', 'echoed', 0.8, modifiers={'moveSpeedPermille': -1000}), melee=True)]),
    'harpoon': item(0, s=16, a=13, dmg=18, mpr=2.25, passives=[now_and_then(
        'twinstrike', 6, {'op': 'damage', 'target': 'target', 'amount': 40, 'damageType': 'melee'},
        on('target', 'echoed', 0.8, modifiers={'moveSpeedPermille': -1000}), melee=True)],
        ability=spell('unit', 'reel', [
            {'op': 'pull', 'target': 'caster', 'amount': 450, 'toward': 'target', 'minDistance': 1.5},
            {'op': 'pull', 'target': 'target', 'amount': 450, 'toward': 'caster', 'minDistance': 1.5}],
            relations=('enemy',), range_=cells(700), mana=100, cooldown=19)),
    'force_staff': item(2200, i=10, hp=125, ability=spell('point', 'gust', [
        {'op': 'pull', 'target': 'caster', 'amount': 860, 'toward': 'point'}],
        range_=cells(1200), radius=1, visible=False, mana=25, cooldown=19)),
    'bloodslinger': item(1000, i=6, mpr=1.1, ability=spell('point', 'sling', [
        {'op': 'damage', 'target': 'target', 'amount': 120, 'damageType': 'spell'},
        on('target', 'burred', 3, modifiers={'moveSpeedPermille': -250})],
        relations=('enemy',), range_=cells(900), radius=cells(275), visible=False, mana=50, cooldown=14)),
    'urn_of_shadows': item(880, mpr=1.1, arm=2, s=2, a=2, i=2, effect={'charges': 2}, passives=[SOULS],
                           ability=soulmist(30, 25, 20)),
    'essence_distiller': item(2000, mpr=1.1, arm=6, mana=150, s=2, a=2, i=2, effect={'charges': 2},
                              passives=[SOULS], ability=soulmist(40, 30, 18)),
    'spirit_vessel': item(2780, mpr=1.1, arm=2, s=8, a=8, i=8, effect={'charges': 2}, passives=[SOULS],
                          ability=soulmist(40, 40, 18)),
    'meteor_hammer': item(2950, s=20, a=4, i=20, mpr=1, ability=comet(150, 60, 24)),
    'starforge': item(6450, s=30, a=14, i=30, mpr=1, ability=comet(250, 90, 20)),
    'crellas_crozier': item(4900, s=5, a=5, i=5, hp=425, mana=425, ability=spell('self', 'hollow-form', [
        {'op': 'status', 'id': 'hollow', 'target': 'caster', 'amount': ticks(4), 'polarity': 'positive',
         'ethereal': True},
        on('target', 'sapped', 4, query={'center': 'caster', 'radius': cells(600), 'relations': ['enemy'],
                                         'maxTargets': 16}, modifiers={'moveSpeedPermille': -300})],
        cooldown=24)),
    'skypiercer': item(7200, s=26, arm=6, hpr=7, ev=150, ability=spell('unit', 'unarm', [
        on('target', 'unarmed', 3, disarm=True)], relations=('enemy',), range_=cells(650), mana=100,
        cooldown=18), passives=[passive(triggers=[{'id': 'parry', 'event': 'damaged', 'cooldownTicks': ticks(8),
                                                   'operations': [
        on('target', 'parried', 2, disarm=True)]}])]),
    # Damage block (D210)
    'vanguard': item(0, hp=250, hpr=6.5, passives=[passive(combatModifiers={'block': {
        'chancePermille': 500, 'amount': 64}})]),
    'crimson_guard': item(3725, hp=250, hpr=11.5, arm=8, **aura(1200, armor=2),
                          passives=[passive(combatModifiers={'block': {'chancePermille': 500, 'amount': 64}})],
                          ability=spell('self', 'shellwall', [
                              {'op': 'status', 'id': 'shellwall', 'target': 'target', 'query': allies(1200),
                               'amount': ticks(12), 'polarity': 'positive', 'dispel': True,
                               'combatModifiers': {'block': {'chancePermille': 1000, 'amount': 70}}}],
                              cooldown=46)),
    # The map's script does the rest of these (D209): charges, gold, refills.
    'magic_stick': item(200, effect=sparks(10), passives=[GATHER], ability=spell(
        'self', 'discharge', release_sparks('caster'), cooldown=13)),
    'magic_wand': item(460, s=2, a=2, i=2, effect=sparks(20), passives=[GATHER], ability=spell(
        'self', 'discharge', release_sparks('caster'), cooldown=13)),
    'holy_locket': item(2250, s=6, a=6, i=6, hp=150, effect=sparks(20), passives=[GATHER], ability=spell(
        'unit', 'discharge', release_sparks('target'), filter_={'heroes': True}, range_=cells(500), cooldown=13)),
    'hand_of_midas': item(2200, aspd=30, ability=spell('unit', 'gild', [mark('gilded', 'target')],
                                                       relations=('enemy',), filter_={'heroes': False},
                                                       range_=cells(600), cooldown=90)),
    'bottle': item(675, effect={'charges': 3, 'maxCharges': 3}, ability=spell('self', 'sip', [
        regen('sipped', 2.5, breaks=False, healthRegenPerSecond=44, manaRegenPerSecond=26)], cooldown=0.5)),
    'mage_slayer': item(2825, hpr=6.5, mpr=2.25, dmg=9, mres=150, passives=[strikes(
        'spellbroken', 3, periodic={'intervalTicks': T, 'damage': 15, 'damageType': 'spell'})]),
})

def swap(into, cooldown=0.0):
    """A use that turns the item into another (D212): a toggle, a switched attribute."""
    return spell('self', 'swap', [{'op': 'replaceItem', 'target': 'caster', 'amount': 1,
                                   'into': f'item.lanes.{into}'}], cooldown=cooldown, recover=0)


def guard(event, **fields):
    """A passive that answers spells (D212): `targeted` for spells aimed at the carrier,
    `cast` for the carrier's own at an enemy."""
    return passive(triggers=[dict({'id': event, 'event': event}, **fields)])


def split_shot(targets, permille, radius=500):
    return passive(combatModifiers={'split': {'targets': targets, 'radius': cells(radius),
                                              'damagePermille': permille}})


def with_triggers(ability, *triggers):
    return dict(ability, triggers=list(triggers))


# Silk Cocoon's brand: the carrier's next spell at an enemy hits harder and slows.
SPELLBRAND = guard('cast', cooldownTicks=ticks(8), operations=[
    {'op': 'damage', 'target': 'target', 'amount': 150, 'damageType': 'spell'},
    on('target', 'branded', 1.5, modifiers={'moveSpeedPermille': -500})])
# The Dew Bubble: a spell aimed at its carrier now and then does nothing.
SPELLGUARD = guard('targeted', block=True, cooldownTicks=ticks(14), operations=[])

MECHANICS.update({
    # Spells answered (D212)
    'infused_raindrop': item(225, mpr=0.8, passives=[passive(combatModifiers={'block': {
        'chancePermille': 1000, 'amount': 120, 'of': 'spells', 'over': 75}})]),
    'phylactery': item(2650, s=7, a=7, i=7, hp=200, mana=200, passives=[SPELLBRAND]),
    'sphere': item(4800, s=10, a=10, i=10, hpr=6.5, mpr=4, passives=[SPELLGUARD], ability=with_triggers(spell(
        'unit', 'pass-bubble', [{'op': 'status', 'id': 'bubbled', 'target': 'target', 'amount': ticks(13),
                                 'polarity': 'positive', 'dispel': False}],
        filter_={'heroes': True}, range_=cells(700), cooldown=14),
        {'id': 'bubble', 'event': 'targeted', 'whileStatus': 'bubbled', 'block': True,
         'cooldownTicks': ticks(14), 'operations': []})),
    'lotus_orb': item(3850, arm=10, hpr=6.5, mpr=4, mana=250, ability=with_triggers(spell('unit', 'mirrorbloom', [
        {'op': 'dispel', 'target': 'target', 'amount': 0, 'damageType': 'spell', 'polarity': 'negative'},
        {'op': 'status', 'id': 'mirrored', 'target': 'target', 'amount': ticks(6), 'polarity': 'positive',
         'dispel': True}], range_=cells(900), mana=175, cooldown=15),
        {'id': 'mirror', 'event': 'targeted', 'whileStatus': 'mirrored', 'reflect': True, 'operations': []})),
    'aeon_disk': item(3000, hp=250, mana=250, passives=[passive(triggers=[{
        'id': 'respite', 'event': 'damaged', 'cooldownTicks': ticks(105),
        'condition': {'kind': 'resource', 'of': 'caster', 'resource': 'health', 'measure': 'fractionPermille',
                      'comparison': 'lt', 'value': 700},
        'operations': [
            {'op': 'dispel', 'target': 'caster', 'amount': 0, 'damageType': 'spell', 'polarity': 'negative'},
            {'op': 'status', 'id': 'respite', 'target': 'caster', 'amount': ticks(2.5), 'polarity': 'positive',
             'dispel': False, 'modifiers': {'invulnerable': True, 'moveSpeedPermille': 750}}]}])]),
    # Range, area and upgrades (D212)
    'aether_lens': item(2275, mana=300, mpr=2.5, crng=225),
    'chasm_stone': item(1100, mana=150, area=120),
    'aghanims_shard': dict(cost=1400, kind='consumable', effect={'permanent': {'upgrades': ['scale']}}),
    'ultimate_scepter': item(0, s=10, a=10, i=10, hp=175, mana=175, effect={'upgrades': ['sigil']}),
    'ultimate_scepter_2': dict(cost=5800, kind='consumable', effect={'permanent': {
        'maxHp': 175, 'maxMana': 175, 'upgrades': ['sigil']}}),
    # Toggles and switches (D212): the use swaps the item for its other form.
    'power_treads': item(0, ms=45, aspd=25, s=10, ability=swap('shifting-treads-agility')),
    'armlet': item(2500, dmg=15, aspd=25, arm=5, hpr=5, ability=swap('gorger-band-gorging')),
    'berserkers_sabatons': item(5000, ms=50, dmg=25, aspd=30, arm=6, ability=swap('bloodsworn-boots-sworn')),
    # Images, pushes, splits and waves
    'manta': item(4650, s=10, a=26, i=10, aspd=12, ms=20, ability=spell('self', 'doubles', [
        {'op': 'dispel', 'target': 'caster', 'amount': 0, 'damageType': 'spell', 'polarity': 'negative'},
        {'op': 'illusion', 'target': 'caster', 'amount': 2, 'durationTicks': ticks(20),
         'damageDealtPermille': 330, 'damageTakenPermille': 3500, 'radius': 2}], mana=125, cooldown=30)),
    'hurricane_pike': item(4450, s=15, a=20, i=15, hp=175, rng=150, ability=spell('unit', 'windthrust', [
        {'op': 'pull', 'target': 'caster', 'amount': 450, 'toward': 'target', 'away': True},
        {'op': 'pull', 'target': 'target', 'amount': 300, 'toward': 'caster', 'away': True},
        {'op': 'status', 'id': 'windthrust', 'target': 'caster', 'amount': ticks(5), 'polarity': 'positive',
         'dispel': False, 'modifiers': {'attackRange': 6, 'attackSpeedPermille': 1000}}],
        relations=('enemy',), range_=cells(450), mana=100, cooldown=23)),
    'specialists_array': item(2700, a=18, dmg=12, passives=[split_shot(1, 700)]),
    'hydras_breath': item(6000, a=30, s=6, dmg=20, rng=150, passives=[
        split_shot(2, 700), strikes('venomed', 3, modifiers={'moveSpeedPermille': -150},
                                    periodic={'intervalTicks': T, 'damage': 15, 'damageType': 'spell'})]),
    'shivas_guard': item(5175, arm=15, i=30, ability=spell('self', 'frostwave', [
        {'op': 'damage', 'target': 'target', 'query': {'center': 'caster', 'radius': cells(900),
                                                        'relations': ['enemy'], 'maxTargets': 32},
         'amount': 200, 'damageType': 'spell'},
        on('target', 'frosted', 4, query={'center': 'caster', 'radius': cells(900), 'relations': ['enemy'],
                                          'maxTargets': 32}, modifiers={'moveSpeedPermille': -400})],
        mana=100, cooldown=30), passives=[passive(
            aura={'radius': cells(1200), 'meleeOnly': False},
            targeting={'kind': 'self', 'relations': ['enemy'], 'allowSelf': False, 'alive': True, 'visible': True,
                       'range': 0, 'outOfRange': 'reject'},
            onRelease=[{'op': 'status', 'id': 'numbed', 'target': 'target', 'amount': 1, 'polarity': 'negative',
                        'dispel': False, 'modifiers': {'attackSpeedPermille': -450}}])]),
    'gungir': item(5750, dmg=30, aspd=30, i=20, hp=175, mana=175, area=120, effect={'onHit': {
        'every': 4, 'radius': cells(650), 'targets': 4, 'damage': 120, 'damageType': 'spell'}},
        ability=spell('point', 'webfall', [on('target', 'webbed', 2, modifiers={'rooted': True}),
                                           {'op': 'damage', 'target': 'target', 'amount': 150,
                                            'damageType': 'spell'}],
                      relations=('enemy',), range_=cells(1100), radius=cells(275), visible=False, mana=200,
                      cooldown=18)),
    'caduceus': item(5600, i=15, s=7, a=7, hp=300, mana=200, passives=[SPELLBRAND], ability=spell(
        'point', 'gust', [{'op': 'pull', 'target': 'caster', 'amount': 860, 'toward': 'point'}],
        range_=cells(1200), radius=1, visible=False, mana=25, cooldown=19)),
    'consecrated_wraps': item(3300, hp=250, s=4, a=4, i=4, mres=200, ability=spell('self', 'grace', [
        {'op': 'status', 'id': 'grace', 'target': 'caster', 'amount': ticks(6), 'polarity': 'positive',
         'dispel': False, 'shield': 250, 'modifiers': {'moveSpeedPermille': 200}}], cooldown=25)),
})

# Forms a use swaps an item between (D212): items the shop never sells, in a cycle back to
# the item itself. (suffix, name, mechanics)
FORMS = {
    'power_treads': [
        ('agility', 'Agility', item(0, ms=45, aspd=25, a=10, ability=swap('shifting-treads-intelligence'))),
        ('intelligence', 'Intelligence', item(0, ms=45, aspd=25, i=10, ability=swap('shifting-treads'))),
    ],
    'armlet': [('gorging', 'Gorging', item(0, dmg=15, aspd=25, arm=5, hpr=-40, s=25,
                                            ability=swap('gorger-band')))],
    'berserkers_sabatons': [('sworn', 'Sworn', item(0, ms=50, dmg=45, aspd=30, arm=6, hpr=-50, s=30,
                                                     ability=swap('bloodsworn-boots')))],
}

# Item text (D112), Dota's way: what an item gives, a line each, with the numbers the item
# really has. Stats, auras, crits, cleaves, blocks, chain lightning and swaps are read from
# the mechanics above; every other use and passive has a line here whose numbers come from
# its ability: `a` is that ability (cd, mana, range, r its area, cast its channel; op[n]
# its n-th operation, s[n] the status its attacks put on, t[n] its n-th trigger), `i` the
# item (charges, maxCharges, and what the map's script gives). An operation has amount,
# r (its area), dur (seconds), dist (a pull's tiles), dps, dot (its damage over dur),
# heal/mana over dur (hprTotal, mprTotal), ms, aspd, armor, hpr, mpr, ls, sls, reflect,
# rng, shield, taken (% magic damage taken), detect, fade, bonus, dealt, takenx; a branch
# has yes[n] and no[n]. Uses add their mana and cooldown themselves.
LINES = {
    # Consumables
    'tpscroll': {'use': 'Active: Homeward — Channels {a.cast}s, then teleports to an allied building.'},
    'clarity': {'use': 'Active: Steep — Restores {a.op[0].mprTotal} mana over {a.op[0].dur}s. Ends when damaged.'},
    'smoke_of_deceit': {'use': 'Active: Shroud — You and allied heroes within {a.op[0].r} tiles turn invisible '
                               'with +{a.op[0].ms}% Movement Speed for {a.op[0].dur}s. Attacking or casting '
                               'breaks it.'},
    'ward_observer': {'use': 'Active: Plant — Plants a watcher that sees {a.op[0].r} tiles for {a.op[0].dur}s.'},
    'ward_sentry': {'use': 'Active: Perch — Plants a watcher that reveals invisible units within {a.op[0].r} '
                           'tiles for {a.op[0].dur}s.'},
    'flask': {'use': 'Active: Soothe — Restores {a.op[0].hprTotal} health over {a.op[0].dur}s. Ends when damaged.'},
    'tango': {'use': 'Active: Graze — Restores {a.op[0].hprTotal} health over {a.op[0].dur}s. {i.charges} charges.'},
    'blood_grenade': {'use': 'Active: Hurl — Deals {a.op[0].amount} damage within {a.r} tiles, then '
                             '{a.op[1].dps} damage per second and a {a.op[1].ms}% slow for {a.op[1].dur}s.'},
    'dust': {'use': 'Active: Unmask — Reveals invisible units within {a.op[0].detect} tiles for {a.op[0].dur}s '
                    'and slows enemy heroes there by {a.op[1].ms}%.'},
    'bottle': {'use': 'Active: Sip — Restores {a.op[0].hprTotal} health and {a.op[0].mprTotal} mana over '
                      '{a.op[0].dur}s. {i.maxCharges} sips; refills at the fountain.'},
    'aghanims_shard': {'item': 'Active: Awaken — Upgrades an ability of your hero for good.'},
    # Attributes
    'ghost': {'use': 'Active: Hollow Form — Turns you ethereal for {a.op[0].dur}s: no attack damage taken or '
                     'dealt, +{a.op[0].taken}% magic damage taken.'},
    # Equipment
    'orb_of_frost': {'passive': 'Passive: Chill — Attacks slow by {a.s[0].ms}% for {a.s[0].dur}s.'},
    'blight_stone': {'passive': 'Passive: Etch — Attacks reduce armor by {a.s[0].armor} for {a.s[0].dur}s.'},
    'orb_of_venom': {'passive': 'Passive: Venom — Attacks on heroes deal {a.s[0].dps} damage per second and '
                                'slow by {a.s[0].ms}% for {a.s[0].dur}s.'},
    # Miscellaneous
    'magic_stick': {'use': 'Active: Discharge — Restores {a.op[0].per} health and mana per charge.',
                    'passive': 'Passive: Gather — Gains a charge when an enemy hero casts within {a.t[0].r} '
                               'tiles. Holds {i.maxCharges}.'},
    'shadow_amulet': {'use': 'Active: Dim — Turns an allied hero invisible for {a.op[0].dur}s after a '
                             '{a.op[0].fade}s fade. Attacking or casting breaks it.'},
    'blink': {'use': 'Active: Leap — Leaps up to {a.range} tiles.'},
    # Accessories
    'magic_wand': {'use': 'Active: Discharge — Restores {a.op[0].per} health and mana per charge.',
                   'passive': 'Passive: Gather — Gains a charge when an enemy hero casts within {a.t[0].r} '
                              'tiles. Holds {i.maxCharges}.'},
    'soul_ring': {'use': 'Active: Bloodprice — Spends {a.op[0].amount} health for {a.op[1].amount} mana.'},
    'orb_of_corrosion': {'passive': 'Passive: Corrode — Attacks reduce armor by {a.s[0].armor}, slow by '
                                    '{a.s[0].ms}% and deal {a.s[0].dps} damage per second for {a.s[0].dur}s.'},
    'bloodslinger': {'use': 'Active: Sling — Deals {a.op[0].amount} damage within {a.r} tiles and slows by '
                            '{a.op[1].ms}% for {a.op[1].dur}s.'},
    'phase_boots': {'use': 'Active: Drift — +{a.op[0].ms}% Movement Speed for {a.op[0].dur}s.'},
    'travel_boots': {'use': 'Active: Wayfare — Channels {a.cast}s, then teleports to an allied building or '
                            'creep.'},
    'mask_of_madness': {'use': 'Active: Rampage — +{a.op[0].aspd}% Attack Speed and +{a.op[0].ms}% Movement '
                                'Speed, but -{a.op[0].armor} Armor, for {a.op[0].dur}s.'},
    'hand_of_midas': {'use': 'Active: Gild — Turns an enemy creep into {i.gildNectar} nectar and {i.gildXp} '
                             'experience.'},
    # Support
    'urn_of_shadows': {'use': 'Active: Soulmist — Spends a charge: an ally regains {a.op[0].yes[0].hprTotal} '
                              'health or an enemy takes {a.op[0].no[0].dot} damage over {a.op[0].yes[0].dur}s.',
                       'passive': 'Passive: Souls — Gains a charge when an enemy hero dies within {a.t[0].r} '
                                  'tiles. Starts with {i.charges}.'},
    'arcane_boots': {'use': 'Active: Wellspring — Restores {a.op[0].amount} mana to allies within {a.op[0].r} '
                            'tiles.'},
    'mekansm': {'use': 'Active: Toll — Heals allies within {a.op[0].r} tiles for {a.op[0].amount}.'},
    'ancient_janggo': {'use': 'Active: Drumroll — Allies within {a.op[0].r} tiles gain +{a.op[0].aspd}% Attack '
                              'Speed and +{a.op[0].ms}% Movement Speed for {a.op[0].dur}s.'},
    'force_staff': {'use': 'Active: Gust — Pushes you {a.op[0].dist} tiles toward a point.'},
    'guardian_greaves': {'use': 'Active: Succour — Dispels you. Allies within {a.op[1].r} tiles regain '
                                '{a.op[1].amount} health and {a.op[2].amount} mana.'},
    'boots_of_bearing': {'use': 'Active: Drumroll — Allies within {a.op[0].r} tiles gain +{a.op[0].aspd}% Attack '
                                'Speed and +{a.op[0].ms}% Movement Speed for {a.op[0].dur}s.'},
    'caduceus': {'use': 'Active: Gust — Pushes you {a.op[0].dist} tiles toward a point.'},
    'holy_locket': {'use': 'Active: Discharge — Restores {a.op[0].per} health and mana per charge to an allied '
                           'hero.',
                    'passive': 'Passive: Gather — Gains a charge when an enemy hero casts within {a.t[0].r} '
                               'tiles. Holds {i.maxCharges}.'},
    'glimmer_cape': {'use': 'Active: Vanish — An allied hero turns invisible and takes {a.op[0].taken}% less '
                            'magic damage for {a.op[0].dur}s.'},
    'pipe': {'use': 'Active: Hazeguard — Shields allies within {a.op[0].r} tiles from {a.op[0].shield} damage '
                    'for {a.op[0].dur}s.'},
    # Magical
    'veil_of_discord': {'use': 'Active: Frailty — Enemy heroes within {a.r} tiles take +{a.op[0].taken}% magic '
                               'damage for {a.op[0].dur}s.'},
    'rod_of_atos': {'use': 'Active: Snare — Roots an enemy for {a.op[0].dur}s.'},
    'cyclone': {'use': 'Active: Twister — Lifts a unit into a cyclone for {a.op[0].dur}s: it cannot act or be '
                       'harmed.'},
    'meteor_hammer': {'use': 'Active: Starfall — Channels {a.cast}s, then deals {a.op[0].amount} damage within '
                             '{a.r} tiles, stuns for {a.op[1].dur}s and burns for {a.op[2].dps} damage per '
                             'second for {a.op[2].dur}s.'},
    'bloodstone': {'use': 'Active: Crimson Pact — +{a.op[0].sls}% Spell Lifesteal for {a.op[0].dur}s.'},
    'gungir': {'use': 'Active: Webfall — Roots enemies within {a.r} tiles for {a.op[0].dur}s and deals '
                      '{a.op[1].amount} damage.'},
    'wind_waker': {'use': 'Active: Twister — Lifts a unit into a cyclone for {a.op[0].dur}s: it cannot act or '
                          'be harmed.'},
    'starforge': {'use': 'Active: Starfall — Channels {a.cast}s, then deals {a.op[0].amount} damage within '
                         '{a.r} tiles, stuns for {a.op[1].dur}s and burns for {a.op[2].dps} damage per second '
                         'for {a.op[2].dur}s.'},
    'dagon': {'use': 'Active: Ember Burst — Deals {a.op[0].amount} damage to an enemy.'},
    'orchid': {'use': 'Active: Hush — Silences an enemy for {a.op[0].dur}s.'},
    'ultimate_scepter': {'item': 'Passive: Awaken — Upgrades an ability of your hero.'},
    'crellas_crozier': {'use': 'Active: Hollow Form — Turns you ethereal for {a.op[0].dur}s and slows enemies '
                               'within {a.op[1].r} tiles by {a.op[1].ms}% for {a.op[1].dur}s.'},
    'bloodthorn': {'use': 'Active: Hush — Silences an enemy for {a.op[0].dur}s.'},
    'ultimate_scepter_2': {'item': 'Active: Awaken — Upgrades an ability of your hero and grants +{i.hp} Health '
                                   'and +{i.mana} Mana for good.'},
    'ethereal_blade': {'use': 'Active: Wisp Blast — Turns a unit ethereal for {a.op[0].dur}s, slows it by '
                              '{a.op[0].ms}% and deals {a.op[1].amount} damage. It takes +{a.op[0].taken}% '
                              'magic damage.'},
    'sheepstick': {'use': 'Active: Shrink — Hexes an enemy for {a.op[0].dur}s: it cannot attack or cast and is '
                          'slowed by {a.op[0].ms}%.'},
    # Armor
    'pavise': {'use': 'Active: Shelter — Shields an ally from {a.op[0].shield} damage for {a.op[0].dur}s.'},
    'solar_crest': {'use': 'Active: Sunlit — An ally gains a {a.op[0].shield} damage shield, +{a.op[0].armor} '
                           'Armor, +{a.op[0].aspd}% Attack Speed and +{a.op[0].ms}% Movement Speed for '
                           '{a.op[0].dur}s.'},
    'crimson_guard': {'use': 'Active: Shellwall — Allies within {a.op[0].r} tiles block {a.op[0].block} damage '
                             'from every attack for {a.op[0].dur}s.'},
    'blade_mail': {'use': 'Active: Backlash — Returns {a.op[0].reflect}% of melee damage taken to attackers for '
                          '{a.op[0].dur}s.'},
    'helm_of_the_dominator': {'use': 'Active: Enthrall — Takes control of an enemy creep.'},
    'consecrated_wraps': {'use': 'Active: Grace — Shields you from {a.op[0].shield} damage with '
                                 '+{a.op[0].ms}% Movement Speed for {a.op[0].dur}s.'},
    'aeon_disk': {'passive': 'Passive: Respite — Hit below {a.t[0].below}% health: dispels you and makes you '
                             'invulnerable with +{a.t[0].op[1].ms}% Movement Speed for {a.t[0].op[1].dur}s. '
                             'Cooldown {a.t[0].cd}s.'},
    'lotus_orb': {'use': 'Active: Mirrorbloom — Dispels an ally, which reflects spells aimed at it for '
                         '{a.op[1].dur}s.'},
    'black_king_bar': {'use': 'Active: Unbowed — Immune to enemy spells for {a.op[0].dur}s.'},
    'shivas_guard': {'use': 'Active: Frostwave — Deals {a.op[0].amount} damage to enemies within {a.op[0].r} '
                            'tiles and slows them by {a.op[1].ms}% for {a.op[1].dur}s.',
                     'passive': 'Aura: Numbing — -{a.op[0].aspd}% Attack Speed for enemies within {a.aura} tiles.'},
    'sphere': {'use': 'Active: Pass Bubble — An allied hero blocks the next spell aimed at it within '
                      '{a.op[0].dur}s.',
               'passive': 'Passive: Spellguard — Blocks a spell aimed at you. Cooldown {a.t[0].cd}s.'},
    'assault': {'passive': 'Aura: Onslaught — -{a.op[0].armor} Armor for enemies within {a.aura} tiles.'},
    # Weapons
    'basher': {'passive': 'Passive: Daze — Attacks have a {a.t[0].chance}% chance to stun for '
                          '{a.t[0].op[1].dur}s and deal {a.t[0].op[0].amount} damage. Cooldown {a.t[0].cd}s.'},
    'invis_sword': {'use': 'Active: Unseen — Turns you invisible with +{a.op[0].ms}% Movement Speed for '
                           '{a.op[0].dur}s. The attack that breaks it deals +{a.op[0].bonus} damage.'},
    'abyssal_blade': {'use': 'Active: Crush — Stuns an enemy for {a.op[0].dur}s.',
                      'passive': 'Passive: Daze — Attacks have a {a.t[0].chance}% chance to stun for '
                                 '{a.t[0].op[1].dur}s and deal {a.t[0].op[0].amount} damage. Cooldown '
                                 '{a.t[0].cd}s.'},
    'silver_edge': {'use': 'Active: Unseen — Turns you invisible with +{a.op[0].ms}% Movement Speed for '
                           '{a.op[0].dur}s. The attack that breaks it deals +{a.op[0].bonus} damage.'},
    'mage_slayer': {'passive': 'Passive: Spellbreak — Attacks burn for {a.s[0].dps} damage per second for '
                               '{a.s[0].dur}s.'},
    'heavens_halberd': {'use': 'Active: Unarm — Disarms an enemy for {a.op[0].dur}s.'},
    'desolator': {'passive': 'Passive: Melt — Attacks reduce armor by {a.s[0].armor} for {a.s[0].dur}s.'},
    'nullifier': {'use': 'Active: Unravel — Removes an enemy\'s buffs.'},
    'skypiercer': {'use': 'Active: Unarm — Disarms an enemy for {a.op[0].dur}s.',
                   'passive': 'Passive: Parry — Disarms an attacker for {a.t[0].op[0].dur}s. Cooldown '
                              '{a.t[0].cd}s.'},
    'manta': {'use': 'Active: Doubles — Dispels you and makes {a.op[1].amount} images for {a.op[1].dur}s. They '
                     'deal {a.op[1].dealt}% damage and take {a.op[1].takenx}%.'},
    'radiance': {'passive': 'Passive: Scorch — Burns enemies within {a.t[0].op[0].r} tiles for '
                            '{a.t[0].perSecond} damage per second.'},
    'monkey_king_bar': {'passive': 'Passive: Unerring — Attacks have a {a.t[0].chance}% chance to deal '
                                   '{a.t[0].op[0].amount} bonus magic damage.'},
    'satanic': {'use': 'Active: Bloodrage — +{a.op[0].ls}% Lifesteal for {a.op[0].dur}s.'},
    # Artifacts
    'hurricane_pike': {'use': 'Active: Windthrust — Pushes you {a.op[0].dist} tiles and an enemy '
                              '{a.op[1].dist} tiles apart. Your attacks gain +{a.op[2].rng} range and '
                              '+{a.op[2].aspd}% Attack Speed for {a.op[2].dur}s.'},
    'echo_sabre': {'passive': 'Passive: Twinstrike — A melee attack deals {a.t[0].op[0].amount} more damage and '
                              'slows by {a.t[0].op[1].ms}% for {a.t[0].op[1].dur}s. Cooldown {a.t[0].cd}s.'},
    'diffusal_blade': {'use': 'Active: Mire — Slows an enemy by {a.op[0].ms}% for {a.op[0].dur}s.',
                       'passive': 'Passive: Mana Sip — Attacks burn {a.t[0].op[0].amount} mana and deal as '
                                  'much damage.'},
    'witch_blade': {'passive': 'Passive: Widow\'s Kiss — An attack poisons for {a.t[0].op[0].dps} damage per '
                               'second and slows by {a.t[0].op[0].ms}% for {a.t[0].op[0].dur}s. Cooldown '
                               '{a.t[0].cd}s.'},
    'harpoon': {'use': 'Active: Reel — Pulls you and an enemy up to {a.op[0].dist} tiles toward each other.',
                'passive': 'Passive: Twinstrike — A melee attack deals {a.t[0].op[0].amount} more damage and '
                           'slows by {a.t[0].op[1].ms}% for {a.t[0].op[1].dur}s. Cooldown {a.t[0].cd}s.'},
    'disperser': {'use': 'Active: Cleanse — Dispels a unit. An ally gains +{a.op[0].yes[1].ms}% Movement Speed, '
                         'an enemy is slowed by {a.op[0].no[1].ms}%, for {a.op[0].yes[1].dur}s.',
                  'passive': 'Passive: Mana Sip — Attacks burn {a.t[0].op[0].amount} mana and deal as much '
                             'damage.'},
    'devastator': {'passive': 'Passive: Widow\'s Kiss — An attack poisons for {a.t[0].op[0].dps} damage per '
                              'second and slows by {a.t[0].op[0].ms}% for {a.t[0].op[0].dur}s. Cooldown '
                              '{a.t[0].cd}s.',
                   'passive-2': 'Passive: Rot — Attacks add +{a.s[0].taken}% magic damage taken for '
                                '{a.s[0].dur}s.'},
    'hydras_breath': {'passive': 'Passive: Manyshot — Ranged attacks hit {a.split} more enemies within '
                                 '{a.splitR} tiles for {a.splitPct}% damage.',
                      'passive-2': 'Passive: Venom Mist — Attacks deal {a.s[0].dps} damage per second and slow '
                                   'by {a.s[0].ms}% for {a.s[0].dur}s.'},
    'overwhelming_blink': {'use': 'Active: Crashing Leap — Leaps up to {a.range} tiles, then deals '
                                  '{a.op[1].amount} damage within {a.op[1].r} tiles and slows by {a.op[2].ms}% '
                                  'for {a.op[2].dur}s.'},
    'swift_blink': {'use': 'Active: Swift Leap — Leaps up to {a.range} tiles, then +{a.op[1].ms}% Movement Speed '
                           'and +{a.op[1].aspd}% Attack Speed for {a.op[1].dur}s.'},
    'arcane_blink': {'use': 'Active: Arcane Leap — Leaps up to {a.range} tiles and restores {a.op[1].amount} '
                            'health and {a.op[2].amount} mana.'},
    'skadi': {'passive': 'Passive: Frostbite — Attacks slow movement by {a.s[0].ms}% and attacks by '
                         '{a.s[0].aspd}% for {a.s[0].dur}s.'},
    # Upgrades
    'travel_boots_2': {'use': 'Active: Wayfare — Channels {a.cast}s, then teleports to an allied unit or '
                              'building.'},
}
for _level in range(2, 6):
    LINES[f'dagon_{_level}'] = LINES['dagon']
for _same in ('essence_distiller', 'spirit_vessel'):
    LINES[_same] = LINES['urn_of_shadows']
SPELLBRAND_LINE = ('Passive: Spellbrand — Your next spell on an enemy deals {a.t[0].op[0].amount} more damage '
                   'and slows by {a.t[0].op[1].ms}% for {a.t[0].op[1].dur}s. Cooldown {a.t[0].cd}s.')
LINES['caduceus']['passive'] = SPELLBRAND_LINE
LINES['phylactery'] = {'passive': SPELLBRAND_LINE}


class N(float):
    """A number as item text shows it, without its sign: whole numbers bare, others to two
    places at most."""

    def __format__(self, spec):
        v = round(abs(float(self)), 2)
        return str(int(v)) if v == int(v) else f'{v:g}'


def facts(**fields):
    return types.SimpleNamespace(**fields)


# Modifier → (fact, divisor): thousandths become percent.
FACT_MODS = {'moveSpeedPermille': ('ms', 10), 'attackSpeedPermille': ('aspd', 10), 'armor': ('armor', 1),
             'healthRegenPerSecond': ('hpr', 1), 'manaRegenPerSecond': ('mpr', 1), 'lifestealPermille': ('ls', 10),
             'spellLifestealPermille': ('sls', 10), 'meleeReflectionPermille': ('reflect', 10),
             'attackRange': ('rng', 1)}


def op_facts(op):
    """What an operation does, as numbers its line can show."""
    timed = op['op'] in ('status', 'vision')
    f = {'amount': N(op.get('amount', 0)), 'r': N((op.get('query') or {}).get('radius', op.get('radius', 0))),
         'dur': N((op.get('amount', 0) if timed else op.get('durationTicks', 0)) / T),
         'dist': N(op.get('amount', 0) / 100), 'shield': N(op.get('shield', 0)),
         'detect': N(op.get('detectionRadius', 0)),
         'per': N(op['scale']['permille'] / 1000 if op.get('scale') else 0),
         'block': N(((op.get('combatModifiers') or {}).get('block') or {}).get('amount', 0)),
         'dealt': N(op.get('damageDealtPermille', 0) / 10)}
    mods = op.get('modifiers', {})
    for key, (name, divisor) in FACT_MODS.items():
        f[name] = N(mods.get(key, 0) / divisor)
    f['hprTotal'], f['mprTotal'] = N(f['hpr'] * f['dur']), N(f['mpr'] * f['dur'])
    periodic = op.get('periodic')
    f['dps'] = N(periodic['damage'] * T / periodic['intervalTicks'] if periodic else 0)
    f['dot'] = N(f['dps'] * f['dur'])
    taken = op.get('damageTakenPermille')
    f['taken'] = N(abs(taken['spell'] - 1000) / 10 if isinstance(taken, dict) else 0)
    f['takenx'] = N(taken / 10 if isinstance(taken, int) else 0)
    hidden = op.get('concealment') or {}
    f['fade'], f['bonus'] = N(hidden.get('fadeTicks', 0) / T), N(hidden.get('attackBonus', 0))
    f['yes'] = [op_facts(o) for o in op.get('then', [])]
    f['no'] = [op_facts(o) for o in op.get('else', [])]
    return facts(**f)


def ability_facts(ability):
    t, c = ability['targeting'], ability['cast']
    split = (ability.get('combatModifiers') or {}).get('split', {})
    return facts(cd=N(c['cooldown']['ticks'] / T), mana=N(c['cost']['amount']), range=N(t['range']),
                 r=N(t.get('radius', 0)), cast=N(c['prepareTicks'] / T), aura=N(ability.get('aura', {}).get('radius', 0)),
                 op=[op_facts(o) for o in ability['onRelease']],
                 s=[op_facts(o) for o in ability.get('statuses', [])],
                 t=[facts(chance=N(x.get('chancePermille', 0) / 10), cd=N(x.get('cooldownTicks', 0) / T),
                          every=N(x.get('intervalTicks', 0) / T), r=N(x.get('radius', 0)),
                          below=N(x.get('condition', {}).get('value', 0) / 10),
                          perSecond=N(x['operations'][0].get('amount', 0) * T / x['intervalTicks']
                                      if x.get('intervalTicks') else 0),
                          op=[op_facts(o) for o in x.get('operations', [])]) for x in ability.get('triggers', [])],
                 split=N(split.get('targets', 0)), splitR=N(split.get('radius', 0)),
                 splitPct=N(split.get('damagePermille', 0) / 10))


def lua_constant(name):
    """A number the map's script keeps (the Gilding Claw's nectar), so the text says the same."""
    with open(os.path.join(HERE, 'defense_of_the_forest.lua')) as f:
        return N(float(re.search(rf'^local {name} = ([0-9.]+)', f.read(), re.M).group(1)))


def item_facts(m):
    effect = m.get('effect', {})
    permanent = effect.get('permanent', {})
    return facts(charges=N(effect.get('charges', 0)), maxCharges=N(effect.get('maxCharges', 0)),
                 hp=N(permanent.get('maxHp', 0)), mana=N(permanent.get('maxMana', 0)),
                 gildNectar=lua_constant('GILD_NECTAR'), gildXp=lua_constant('GILD_XP'))


def signed(value, unit=''):
    return ('-' if value < 0 else '+') + format(N(value)) + unit


# Stat lines in Dota's order: (name, unit, value of the mechanics).
STATS = (('Damage', '', lambda e, d: e.get('damage', 0) + d.get('damage', 0)),
         ('Attack Speed', '%', lambda e, d: d.get('attackSpeedPermille', 0) / 10),
         ('Armor', '', lambda e, d: e.get('armor', 0) + d.get('armor', 0)),
         ('Evasion', '%', None),
         ('Health', '', lambda e, d: e.get('maxHp', 0) + d.get('maxHp', 0)),
         ('Mana', '', lambda e, d: d.get('maxMana', 0)),
         ('Health Regeneration', '', lambda e, d: d.get('healthRegenPerSecond', 0)),
         ('Mana Regeneration', '', lambda e, d: d.get('manaRegenPerSecond', 0)),
         ('Movement Speed', '%', lambda e, d: d.get('moveSpeedPermille', 0) / 10),
         ('Lifesteal', '%', lambda e, d: d.get('lifestealPermille', 0) / 10),
         ('Spell Lifesteal', '%', lambda e, d: d.get('spellLifestealPermille', 0) / 10),
         ('Magic Resistance', '%', None),
         ('Cooldown Reduction', '%', lambda e, d: d.get('cooldownReductionPermille', 0) / 10),
         ('Attack Range (ranged)', '', lambda e, d: round(d.get('attackRange', 0), 1)),
         ('Cast Range', '', lambda e, d: round(d.get('castRange', 0), 1)),
         ('Area of Effect', '%', lambda e, d: d.get('areaPermille', 0) / 10))
# An aura's modifiers as lines: (modifier, name, divisor, unit).
AURA_STATS = (('damagePermille', 'Damage', 10, '%'), ('attackSpeedPermille', 'Attack Speed', 10, '%'),
              ('armor', 'Armor', 1, ''), ('healthRegenPerSecond', 'Health Regeneration', 1, ''),
              ('manaRegenPerSecond', 'Mana Regeneration', 1, ''), ('lifestealPermille', 'Lifesteal', 10, '%'),
              ('spellLifestealPermille', 'Spell Lifesteal', 10, '%'))


def ordinal(n):
    return f'{n}{ {1: "st", 2: "nd", 3: "rd"}.get(n if n < 20 else n % 10, "th") }'


def known_passive(p, name):
    """A passive told by its shape alone: (stats it adds, its line or None), or None."""
    combat = p.get('combatModifiers')
    if combat and not p.get('triggers') and not p.get('statuses'):
        stats, lines = {}, []
        if 'evasionPermille' in combat:
            stats['Evasion'] = combat['evasionPermille'] / 10
        if 'critical' in combat:
            c = combat['critical']
            lines.append(f'Passive: Deep Cut — {N(c["chancePermille"] / 10)}% chance to deal '
                         f'{N(c["multiplierPermille"] / 10)}% damage.')
        if 'cleave' in combat:
            c = combat['cleave']
            lines.append(f'Passive: Sweep — Attacks also hit enemies within {N(c["radius"])} tiles in front for '
                         f'{N(c["damagePermille"] / 10)}% damage.')
        if 'block' in combat:
            b = combat['block']
            if b.get('of') == 'spells':
                lines.append(f'Passive: {name} — Blocks {N(b["amount"])} damage of each spell hit over '
                             f'{N(b["over"])}.')
            else:
                lines.append(f'Passive: Deflect — {N(b["chancePermille"] / 10)}% chance to block '
                             f'{N(b["amount"])} attack damage.')
        bonus = combat.get('attackBonus')
        if bonus and not bonus.get('status') and bonus.get('filter') == {'heroes': False, 'buildings': False}:
            lines.append(f'Passive: Gnaw — +{N(bonus["amount"])} damage against creeps.')
        if 'split' in combat:
            s = combat['split']
            lines.append(f'Passive: Scatter — Ranged attacks hit {N(s["targets"])} more '
                         f'{"enemy" if s["targets"] == 1 else "enemies"} within {N(s["radius"])} tiles for '
                         f'{N(s["damagePermille"] / 10)}% damage.')
        if len(lines) + len(stats) == len(combat):
            return stats, lines
        return None
    ops = p.get('onRelease', [])
    if p.get('aura', {}).get('radius') == 1 and len(ops) == 1 and ops[0]['target'] == 'caster':
        if set(ops[0].get('damageTakenPermille', {})) == {'spell'}:
            return {'Magic Resistance': (1000 - ops[0]['damageTakenPermille']['spell']) / 10}, []
        if ops[0].get('detectionRadius'):
            return {}, [f'Passive: {name} — Reveals invisible units within {N(ops[0]["detectionRadius"])} tiles.']
    return None


def ability_text(line):
    """An item's ability as its line names and tells it: (name, description)."""
    kind, rest = line.split(': ', 1)
    if ' — ' in rest:
        return tuple(rest.split(' — ', 1))
    return kind, rest


def describe(entry, m, names):
    """An item's text: its lines, and its abilities' (name, description) by slot ('use',
    'passive', 'passive-2', …). `names` gives the items a swap may turn into, by slug."""
    dota, lines = entry['dota'], LINES.get(entry['dota'], {})
    labels = entry.get('active', '').split(' / ')
    effect, mods = m.get('effect', {}), m.get('mods', {})
    i = item_facts(m)
    actives, passives, auras, slots, stats = [], [], [], {}, {}
    for n, p in enumerate(m.get('passives', [])):
        slot = 'passive' + (f'-{n + 1}' if n else '')
        if slot in lines:
            line = lines[slot].format(a=ability_facts(p), i=i)
            (auras if line.startswith('Aura') else passives).append(line)
            slots[slot] = ability_text(line)
            continue
        known = known_passive(p, labels[-1])
        if known is None:
            raise ValueError(f'{dota}: {slot} needs a line in LINES')
        more, told = known
        stats.update(more)
        passives += told
        slots[slot] = ability_text(told[0]) if told else next(
            (k, f'{signed(v, "%")} {k}') for k, v in more.items())
    if 'ability' in m:
        ability = m['ability']
        a = ability_facts(ability)
        swap = ability['onRelease'][0]
        if swap['op'] == 'replaceItem':
            line = f'Active: {labels[0]} — Switches to {names[swap["into"].split(".")[-1]]}.'
        else:
            if 'use' not in lines:
                raise ValueError(f'{dota}: its use needs a line in LINES')
            line = lines['use'].format(a=a, i=i)
            if a.mana:
                line += f' Mana {format(a.mana)}.'
            if float(a.cd) > 1:
                line += f' Cooldown {format(a.cd)}s.'
        actives.append(line)
        slots['use'] = ability_text(line)
    # What the item does by itself, without an ability.
    if effect.get('heal'):
        actives.append(f'Active: {labels[0]} — Restores {N(effect["heal"])} health.')
    active = effect.get('active', {})
    if active.get('mana'):
        actives.append(f'Active: {labels[0]} — Restores {N(active["mana"])} mana.')
    if active.get('reduceAbilityCooldownTicks'):
        actives.append(f'Active: {labels[0]} — Resets your hero\'s ability cooldowns. Cooldown '
                       f'{N(active["cooldownTicks"] / T)}s.')
    if 'item' in lines:
        (actives if lines['item'].startswith('Active') else passives).append(lines['item'].format(i=i))
    hit = effect.get('onHit')
    if hit:
        passives.append(f'Passive: Forked Spark — Every {ordinal(hit["every"])} attack arcs {N(hit["damage"])} '
                        f'damage to up to {N(hit["targets"])} enemies within {N(hit["radius"])} tiles.')
    aura = m.get('aura')
    if aura:
        bits = [signed(aura['modifiers'][k] / d, unit) + ' ' + name
                for k, name, d, unit in AURA_STATS if aura['modifiers'].get(k)]
        if len(bits) != len(aura['modifiers']):
            raise ValueError(f'{dota}: an aura modifier without a line')
        auras.insert(0, f'Aura: {", ".join(bits)} for {aura["target"]} within {N(aura["radius"])} tiles.')
    out = []
    s, a_, i_ = m.get('attrs', (0, 0, 0))
    if s and s == a_ == i_:
        out.append(f'+{s} All Attributes')
    else:
        out += [f'{signed(v)} {k}' for k, v in (('Strength', s), ('Agility', a_), ('Intelligence', i_)) if v]
    for name, unit, value in STATS:
        v = stats.get(name, 0) if value is None else value(effect, mods)
        if v:
            out.append(f'{signed(v, unit)} {name}')
    return out + actives + passives + auras, slots


# Items the shop never sells that a script swaps in: the Dew Gourd with fewer sips left.
VARIANTS = {}

# The shop panel's tabs (D207) by the catalogue's tab keys (Dota's shop keys): Dota's two
# groups, `<group>.<tab>`, labelled `shop-group.<group>` and `shop-tab.<tab>`. The catalogue's
# `upgrades` are an item's later levels: never listed (Dota lists level 1 only), sold from
# the level before them, under its tab.
TAB = {'consumables': 'basics.consumables', 'attributes': 'basics.attributes', 'weapons_armor': 'basics.equipment',
       'misc': 'basics.miscellaneous', 'secretshop': 'basics.secret-shop', 'basics': 'upgrades.accessories',
       'support': 'upgrades.support', 'magics': 'upgrades.magical', 'defense': 'upgrades.armor',
       'weapons': 'upgrades.weapons', 'artifacts': 'upgrades.artifacts'}
GROUPS = {'basics': 'Basics', 'upgrades': 'Upgrades'}
LEVELS = 'upgrades'


BY_SLUG = {e['slug']: e for t in CATALOGUE['tabs'] for e in t['items']}
TAB_OF = {e['slug']: t['key'] for t in CATALOGUE['tabs'] for e in t['items']}
RECIPE_ICON = 'asset.icons.defense-of-the-forest.item-recipe'


def tab_of(entry):
    """An item's shop tab; a later level's is its first level's."""
    key = TAB_OF[entry['slug']]
    return tab_of(BY_SLUG[entry['components'][0]]) if key == LEVELS else TAB[key]


def parts(entry):
    """An item's parts by slug, its recipe scroll as 'recipe' (D198, D208)."""
    return entry.get('components') or []


def ready(entry, seen=()):
    """Whether an item has its numbers and every part of it does too."""
    if entry['dota'] not in MECHANICS or entry['slug'] in seen:
        return False
    return all(p == 'recipe' or (p in BY_SLUG and ready(BY_SLUG[p], seen + (entry['slug'],)))
               for p in parts(entry))


def scroll_cost(entry):
    """What the recipe scroll costs: the item's price less its parts'."""
    cost = MECHANICS[entry['dota']]['cost']
    return cost - sum(MECHANICS[BY_SLUG[p]['dota']]['cost'] for p in parts(entry) if p != 'recipe')


# An item made of parts alone costs what they do (twice over, for parts made of parts).
for _entry in list(BY_SLUG.values()) * 2:
    if parts(_entry) and 'recipe' not in parts(_entry) and ready(_entry):
        MECHANICS[_entry['dota']]['cost'] = sum(MECHANICS[BY_SLUG[p]['dota']]['cost'] for p in parts(_entry))


# Item uses a computer hero leaves alone: journeys, scouting and stealth are the player's.
NO_AI = {'tpscroll', 'travel_boots', 'travel_boots_2', 'smoke_of_deceit', 'ward_observer', 'ward_sentry',
         'dust', 'force_staff', 'caduceus', 'power_treads', 'armlet', 'berserkers_sabatons'}


def use_ai(dota, ability):
    """When a computer hero uses an item's use (D207), from what it does: an escape for a
    leap, a hurt hero's for healing, at enemies for harm, and a self buff when a fight is
    near."""
    if dota in NO_AI:
        return None
    ops = ability['onRelease']
    kind = ability['targeting']['kind']
    relations = ability['targeting']['relations']
    ai = {'preference': 'enemy', 'intervalTicks': 20}
    if kind == 'point' and any(o['op'] == 'teleport' and o['target'] == 'caster' for o in ops):
        ai['intent'] = 'escape'
    elif relations == ['ally'] or any(o['op'] in ('heal', 'mana') for o in ops) or any(
            o['op'] == 'status' and o.get('modifiers', {}).get('healthRegenPerSecond') for o in ops):
        ai['preference'] = 'wounded-ally'
    elif kind == 'self':
        ai['threatRadius'] = 12
    return ai


def built():
    """(tab key, catalogue entry, mechanics) of every item with its numbers, in shop order."""
    for tab in CATALOGUE['tabs']:
        for entry in tab['items']:
            if ready(entry):
                yield tab, entry, MECHANICS[entry['dota']]


def missing():
    """Catalogue items not built yet, by slug."""
    return [e['slug'] for t in CATALOGUE['tabs'] for e in t['items'] if not ready(e)]


def item_id(slug):
    return f'item.lanes.{slug}'


# What each item's use and passives play (D212): (ability, event, anchor, effect, status id
# for a status's own look, whether it lasts as long as the status). The effects are documents
# in the map's effects/items/.
ITEM_FX = {
    'tpscroll': [
        ('use', 'accepted', 'caster', 'channel-gold-30', None, False),
        ('use', 'released', 'caster', 'blink-out-gold', None, False),
        ('use', 'teleported', 'target', 'blink-in-gold', None, False),
    ],
    'clarity': [
        ('use', 'statusApplied', 'target', 'heal-violet', 'steep', False),
    ],
    'smoke_of_deceit': [
        ('use', 'released', 'caster', 'fade-shadow', None, False),
    ],
    'ward_observer': [
        ('use', 'visionCreated', 'target', 'ward-gold', None, False),
    ],
    'ward_sentry': [
        ('use', 'visionCreated', 'target', 'ward-violet', None, False),
    ],
    'flask': [
        ('use', 'statusApplied', 'target', 'heal-gold', 'soothe', False),
    ],
    'tango': [
        ('use', 'statusApplied', 'target', 'heal-gold', 'graze', False),
    ],
    'blood_grenade': [
        ('use', 'released', 'target', 'blast-crimson-4', None, False),
        ('use', 'statusApplied', 'target', 'debuff-crimson', 'bled', False),
    ],
    'dust': [
        ('use', 'statusApplied', 'target', 'buff-gold', 'eyes', False),
        ('use', 'statusApplied', 'target', 'debuff-violet', 'dusted', False),
    ],
    'bottle': [
        ('use', 'statusApplied', 'target', 'heal-gold', 'sipped', False),
    ],
    'ghost': [
        ('use', 'statusApplied', 'target', 'ethereal-wind', 'hollow', True),
    ],
    'magic_stick': [
        ('use', 'released', 'caster', 'heal-gold', None, False),
    ],
    'shadow_amulet': [
        ('use', 'released', 'caster', 'fade-shadow', None, False),
    ],
    'blink': [
        ('use', 'released', 'caster', 'blink-out-violet', None, False),
        ('use', 'teleported', 'target', 'blink-in-violet', None, False),
    ],
    'magic_wand': [
        ('use', 'released', 'caster', 'heal-gold', None, False),
    ],
    'power_treads': [
        ('use', 'released', 'caster', 'swap-steel', None, False),
    ],
    'soul_ring': [
        ('use', 'manaRestored', 'target', 'heal-violet', None, False),
    ],
    'bloodslinger': [
        ('use', 'released', 'target', 'blast-amber-4', None, False),
        ('use', 'statusApplied', 'target', 'debuff-amber', 'burred', False),
    ],
    'phase_boots': [
        ('use', 'statusApplied', 'target', 'buff-gold', 'drift', False),
    ],
    'travel_boots': [
        ('use', 'accepted', 'caster', 'channel-gold-30', None, False),
        ('use', 'released', 'caster', 'blink-out-gold', None, False),
        ('use', 'teleported', 'target', 'blink-in-gold', None, False),
    ],
    'mask_of_madness': [
        ('use', 'statusApplied', 'target', 'buff-crimson', 'rampage', False),
    ],
    'hand_of_midas': [
        ('use', 'released', 'target', 'impact-gold', None, False),
    ],
    'urn_of_shadows': [
        ('use', 'statusApplied', 'target', 'heal-gold', 'soothed', False),
        ('use', 'statusApplied', 'target', 'debuff-crimson', 'soulburn', False),
    ],
    'arcane_boots': [
        ('use', 'manaRestored', 'target', 'heal-violet', None, False),
    ],
    'mekansm': [
        ('use', 'healed', 'target', 'heal-gold', None, False),
    ],
    'essence_distiller': [
        ('use', 'statusApplied', 'target', 'heal-gold', 'soothed', False),
        ('use', 'statusApplied', 'target', 'debuff-crimson', 'soulburn', False),
    ],
    'ancient_janggo': [
        ('use', 'statusApplied', 'target', 'buff-gold', 'drumroll', False),
    ],
    'force_staff': [
        ('use', 'released', 'caster', 'gust-wind', None, False),
    ],
    'guardian_greaves': [
        ('use', 'dispelled', 'target', 'cleanse-steel', None, False),
        ('use', 'healed', 'target', 'heal-gold', None, False),
        ('use', 'manaRestored', 'target', 'heal-violet', None, False),
    ],
    'spirit_vessel': [
        ('use', 'statusApplied', 'target', 'heal-gold', 'soothed', False),
        ('use', 'statusApplied', 'target', 'debuff-crimson', 'soulburn', False),
    ],
    'boots_of_bearing': [
        ('use', 'statusApplied', 'target', 'buff-gold', 'drumroll', False),
    ],
    'caduceus': [
        ('use', 'released', 'caster', 'gust-wind', None, False),
        ('passive', 'damaged', 'target', 'impact-violet-06', None, False),
    ],
    'holy_locket': [
        ('use', 'released', 'target', 'heal-gold', None, False),
    ],
    'glimmer_cape': [
        ('use', 'released', 'caster', 'fade-shadow', None, False),
    ],
    'pipe': [
        ('use', 'statusApplied', 'target', 'shield-steel', 'hazeguard', True),
    ],
    'veil_of_discord': [
        ('use', 'statusApplied', 'target', 'debuff-violet', 'frail', False),
    ],
    'rod_of_atos': [
        ('use', 'statusApplied', 'target', 'root-earth', 'snared', True),
    ],
    'cyclone': [
        ('use', 'statusApplied', 'target', 'cyclone-wind', 'twister', True),
    ],
    'meteor_hammer': [
        ('use', 'accepted', 'target', 'channel-fire-25', None, False),
        ('use', 'released', 'target', 'blast-fire-4', None, False),
        ('use', 'statusApplied', 'target', 'stun-gold', 'starstruck', True),
        ('use', 'statusApplied', 'target', 'debuff-fire', 'starburnt', False),
    ],
    'bloodstone': [
        ('use', 'statusApplied', 'target', 'buff-crimson', 'crimson', False),
    ],
    'gungir': [
        ('use', 'statusApplied', 'target', 'root-earth', 'webbed', True),
        ('use', 'released', 'target', 'blast-earth-4', None, False),
    ],
    'wind_waker': [
        ('use', 'statusApplied', 'target', 'cyclone-wind', 'twister', True),
    ],
    'starforge': [
        ('use', 'accepted', 'target', 'channel-fire-25', None, False),
        ('use', 'released', 'target', 'blast-fire-4', None, False),
        ('use', 'statusApplied', 'target', 'stun-gold', 'starstruck', True),
        ('use', 'statusApplied', 'target', 'debuff-fire', 'starburnt', False),
    ],
    'phylactery': [
        ('passive', 'damaged', 'target', 'impact-violet-06', None, False),
    ],
    'dagon': [
        ('use', 'released', 'target', 'impact-fire-1', None, False),
    ],
    'orchid': [
        ('use', 'statusApplied', 'target', 'silence-violet', 'hushed', True),
    ],
    'crellas_crozier': [
        ('use', 'statusApplied', 'target', 'ethereal-violet', 'hollow', True),
        ('use', 'statusApplied', 'target', 'debuff-violet', 'sapped', False),
    ],
    'bloodthorn': [
        ('use', 'statusApplied', 'target', 'silence-violet', 'hushed', True),
    ],
    'ethereal_blade': [
        ('use', 'statusApplied', 'target', 'ethereal-violet', 'wisped', True),
        ('use', 'released', 'target', 'impact-violet-1', None, False),
    ],
    'sheepstick': [
        ('use', 'statusApplied', 'target', 'silence-violet', 'shrunk', True),
    ],
    'pavise': [
        ('use', 'statusApplied', 'target', 'shield-gold', 'shelter', True),
    ],
    'armlet': [
        ('use', 'released', 'caster', 'swap-crimson', None, False),
    ],
    'solar_crest': [
        ('use', 'statusApplied', 'target', 'shield-gold', 'sunlit', True),
    ],
    'crimson_guard': [
        ('use', 'statusApplied', 'target', 'buff-steel', 'shellwall', False),
    ],
    'berserkers_sabatons': [
        ('use', 'released', 'caster', 'swap-crimson', None, False),
    ],
    'blade_mail': [
        ('use', 'statusApplied', 'target', 'buff-steel', 'backlash', False),
    ],
    'helm_of_the_dominator': [
        ('use', 'converted', 'target', 'debuff-violet', None, False),
    ],
    'consecrated_wraps': [
        ('use', 'statusApplied', 'target', 'shield-gold', 'grace', True),
    ],
    'aeon_disk': [
        ('passive', 'dispelled', 'target', 'cleanse-steel', None, False),
        ('passive', 'statusApplied', 'target', 'shield-gold', 'respite', True),
    ],
    'lotus_orb': [
        ('use', 'dispelled', 'target', 'cleanse-steel', None, False),
        ('use', 'statusApplied', 'target', 'buff-steel', 'mirrored', False),
    ],
    'black_king_bar': [
        ('use', 'statusApplied', 'target', 'empowered-gold', 'unbowed', True),
    ],
    'shivas_guard': [
        ('use', 'released', 'caster', 'blast-frost-13', None, False),
        ('use', 'statusApplied', 'target', 'debuff-frost', 'frosted', False),
    ],
    'sphere': [
        ('use', 'statusApplied', 'target', 'buff-wind', 'bubbled', False),
    ],
    'basher': [
        ('passive', 'damaged', 'target', 'impact-gold-06', None, False),
        ('passive', 'statusApplied', 'target', 'stun-gold', 'bashed', True),
    ],
    'invis_sword': [
        ('use', 'released', 'caster', 'fade-shadow', None, False),
    ],
    'abyssal_blade': [
        ('use', 'statusApplied', 'target', 'stun-gold', 'crushed', True),
        ('passive', 'damaged', 'target', 'impact-gold-06', None, False),
        ('passive', 'statusApplied', 'target', 'stun-gold', 'bashed', True),
    ],
    'silver_edge': [
        ('use', 'released', 'caster', 'fade-shadow', None, False),
    ],
    'heavens_halberd': [
        ('use', 'statusApplied', 'target', 'silence-steel', 'unarmed', True),
    ],
    'nullifier': [
        ('use', 'dispelled', 'target', 'cleanse-steel', None, False),
    ],
    'skypiercer': [
        ('use', 'statusApplied', 'target', 'silence-steel', 'unarmed', True),
        ('passive', 'statusApplied', 'target', 'silence-steel', 'parried', True),
    ],
    'manta': [
        ('use', 'dispelled', 'target', 'cleanse-steel', None, False),
        ('use', 'released', 'caster', 'images-wind', None, False),
    ],
    'monkey_king_bar': [
        ('passive', 'damaged', 'target', 'impact-violet-06', None, False),
    ],
    'satanic': [
        ('use', 'statusApplied', 'target', 'buff-crimson', 'bloodrage', False),
    ],
    'hurricane_pike': [
        ('use', 'released', 'caster', 'gust-wind', None, False),
        ('use', 'statusApplied', 'target', 'buff-wind', 'windthrust', False),
    ],
    'echo_sabre': [
        ('passive', 'damaged', 'target', 'impact-steel-06', None, False),
    ],
    'diffusal_blade': [
        ('use', 'statusApplied', 'target', 'debuff-violet', 'mired', False),
        ('passive', 'drained', 'target', 'impact-violet-06', None, False),
    ],
    'harpoon': [
        ('use', 'released', 'caster', 'gust-wind', None, False),
        ('passive', 'damaged', 'target', 'impact-amber-06', None, False),
    ],
    'disperser': [
        ('use', 'dispelled', 'target', 'cleanse-steel', None, False),
        ('use', 'statusApplied', 'target', 'buff-gold', 'cleansed', False),
        ('use', 'statusApplied', 'target', 'debuff-violet', 'mired', False),
        ('passive', 'drained', 'target', 'impact-violet-06', None, False),
    ],
    'overwhelming_blink': [
        ('use', 'released', 'caster', 'blink-out-fire', None, False),
        ('use', 'teleported', 'target', 'blink-in-fire', None, False),
        ('use', 'released', 'caster', 'blast-fire-6', None, False),
        ('use', 'statusApplied', 'target', 'debuff-fire', 'crashed', False),
    ],
    'swift_blink': [
        ('use', 'released', 'caster', 'blink-out-wind', None, False),
        ('use', 'teleported', 'target', 'blink-in-wind', None, False),
        ('use', 'statusApplied', 'target', 'buff-wind', 'swift', False),
    ],
    'arcane_blink': [
        ('use', 'released', 'caster', 'blink-out-violet', None, False),
        ('use', 'teleported', 'target', 'blink-in-violet', None, False),
        ('use', 'healed', 'target', 'heal-gold', None, False),
        ('use', 'manaRestored', 'target', 'heal-violet', None, False),
    ],
    'travel_boots_2': [
        ('use', 'accepted', 'caster', 'channel-gold-20', None, False),
        ('use', 'released', 'caster', 'blink-out-gold', None, False),
        ('use', 'teleported', 'target', 'blink-in-gold', None, False),
    ],
    'dagon_2': [
        ('use', 'released', 'target', 'impact-fire-1', None, False),
    ],
    'dagon_3': [
        ('use', 'released', 'target', 'impact-fire-1', None, False),
    ],
    'dagon_4': [
        ('use', 'released', 'target', 'impact-fire-1', None, False),
    ],
    'dagon_5': [
        ('use', 'released', 'target', 'impact-fire-1', None, False),
    ],
}


def effects_of(dota, which):
    """The effect bindings of an item's use (`which` 'use') or passive ('passive', 'passive-2')."""
    out = []
    for ability, event, anchor, effect, status, lasting in ITEM_FX.get(dota, ()):
        if ability != which:
            continue
        b = {'id': ('%s-%s%s' % (event, effect, '-' + status if status else ''))[:64],
             'effect': 'effect.lanes.fx.' + effect, 'event': event, 'anchor': anchor}
        if status:
            b['statusId'] = status
        if lasting:
            b['lifetime'] = 'status'
        out.append(b)
    return out


def files(out, text):
    """Adds the shop's items, their abilities, texts and the attribute library."""
    attributes = {}
    # Item names by slug, the forms a swap turns an item into among them.
    names = {}
    for _, entry, _ in built():
        names[entry['slug']] = entry['name']
        for suffix, label, _ in FORMS.get(entry['dota'], ()):
            names[f"{entry['slug']}-{suffix}"] = f"{entry['name']} ({label})"

    def one(tab, entry, m, slug, name, sold=True):
        """One item: its definition, abilities, texts and attributes; a form (`sold`
        False) has no recipe or variants of its own."""
        iid = item_id(slug)
        icon = f'asset.icons.defense-of-the-forest.item-{entry["slug"]}'
        effect = {'type': m.get('kind', 'equipment')}
        if effect['type'] == 'equipment':
            effect.update({'damage': 0, 'armor': 0, 'maxHp': 0})
        else:
            effect['heal'] = 0
        effect.update(m.get('effect', {}))
        if m.get('mods'):
            effect['modifiers'] = m['mods']
        if m.get('aura'):
            effect['aura'] = m['aura']
        lines, slots = describe(entry, m, names)
        # Supplies stack: another bought adds its charges to the one held (D213).
        if effect['type'] == 'consumable' and tab['key'] == 'consumables':
            effect['stacks'] = True
        abilities = []
        for n, passive_ in enumerate(m.get('passives', [])):
            pid = f'ability.lanes.item-{slug}-passive' + (f'-{n + 1}' if n else '')
            ability = dict({'id': pid}, **passive_)
            ability['presentation'] = {'icon': icon, 'animations': ANIMATIONS,
                                       'effects': effects_of(entry['dota'], 'passive' + (f'-{n + 1}' if n else ''))}
            out[f'abilities/items/{slug}-passive{f"-{n + 1}" if n else ""}.json'] = ability
            abilities.append(pid)
            text[f'{pid}.name'], text[f'{pid}.description'] = slots['passive' + (f'-{n + 1}' if n else '')]
        if 'ability' in m:
            aid = f'ability.lanes.item-{slug}'
            ability = dict({'id': aid}, **m['ability'])
            ability['presentation'] = {'icon': icon, 'animations': ANIMATIONS,
                                       'effects': effects_of(entry['dota'], 'use')}
            for op in ability['onRelease']:
                if op['op'] == 'status':
                    op.setdefault('dispel', op.get('polarity') == 'negative')
            out[f'abilities/items/{slug}.json'] = ability
            abilities.append(aid)
            ai = use_ai(entry['dota'], m['ability'])
            if ai:
                effect['ai'] = ai
            text[f'{aid}.name'], text[f'{aid}.description'] = slots['use']
        if abilities:
            effect['abilities'] = abilities
        definition = {'id': iid, 'model': MODEL, 'icon': icon, 'stackLimit': 1, 'behaviors': {},
                      'itemEffect': effect}
        if sold and parts(entry):
            recipe = [item_id(p) for p in parts(entry) if p != 'recipe']
            if 'recipe' in parts(entry):
                scroll = item_id(f'recipe-{slug}')
                recipe.append(scroll)
                out[f'items/shop/recipes/{slug}.json'] = {
                    'id': scroll, 'model': MODEL, 'icon': RECIPE_ICON, 'stackLimit': 1, 'behaviors': {},
                    'itemEffect': {'type': 'consumable', 'heal': 0}}
                text[f'{scroll}.name'] = 'Recipe'
                text[f'{scroll}.description'] = f'Combines into {entry["name"]}.'
            definition['recipe'] = recipe
        folder = tab_of(entry).split('.', 1)[1]
        out[f'items/shop/{folder}/{slug}.json'] = definition
        for variant, sips in VARIANTS.get(entry['dota'], ()) if sold else ():
            copy = json.loads(json.dumps(definition))
            copy['id'] = item_id(variant)
            if not sips:
                copy['itemEffect'].pop('abilities', None)
                copy['itemEffect'].pop('ai', None)
            out[f'items/shop/{folder}/{variant}.json'] = copy
            text[f'{item_id(variant)}.name'] = entry['name'] + (f' ({sips})' if sips else ' (empty)')
            text[f'{item_id(variant)}.description'] = '\n'.join(lines)
        text[f'{iid}.name'] = name
        text[f'{iid}.description'] = '\n'.join(lines)
        if m.get('attrs'):
            attributes[iid] = m['attrs']

    for tab, entry, m in built():
        one(tab, entry, m, entry['slug'], entry['name'])
        for suffix, label, form in FORMS.get(entry['dota'], ()):
            one(tab, entry, form, f"{entry['slug']}-{suffix}", f"{entry['name']} ({label})", sold=False)
    for tab in CATALOGUE['tabs']:
        if tab['key'] in TAB:
            text[f'shop-tab.{TAB[tab["key"]].split(".", 1)[1]}'] = tab['name']
    for group, label in GROUPS.items():
        text[f'shop-group.{group}'] = label
    lines = ['-- The attributes the shop\'s items give (D207), by item: strength, agility, intelligence.',
             '-- Written by tools/maps/defense_of_the_forest_items.py.', 'return {']
    lines += [f'  ["{iid}"] = {{{s}, {a}, {i}}},' for iid, (s, a, i) in sorted(attributes.items())]
    lines.append('}')
    out['scripts/dotf/items.lua'] = '\n'.join(lines) + '\n'


def wares(secret):
    """The wares of a home shop (every tab but the secret shop's) or a secret shop. An
    item's later levels are hidden: bought from the level before them (D208)."""
    out = []
    for tab, entry, m in built():
        if (tab['key'] == 'secretshop') != secret:
            continue
        most, every = m.get('stock', (None, None))
        most, restock = (most, ticks(every)) if most else UNLIMITED
        price = [{'item': 'item.nectar', 'amount': m['cost']}] if m['cost'] else []
        ware = {'item': item_id(entry['slug']), 'price': price, 'stock': most, 'restockTicks': restock,
                'tab': tab_of(entry)}
        if tab['key'] == LEVELS:
            ware['hidden'] = True
        out.append(ware)
    # Recipe scrolls are hidden: they are bought with their item (D208).
    if not secret:
        for tab, entry, m in built():
            if 'recipe' in parts(entry):
                out.append({'item': item_id(f'recipe-{entry["slug"]}'),
                            'price': [{'item': 'item.nectar', 'amount': scroll_cost(entry)}],
                            'stock': UNLIMITED[0], 'restockTicks': UNLIMITED[1], 'hidden': True})
    return out
