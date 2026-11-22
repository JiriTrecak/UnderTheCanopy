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

HERE = os.path.dirname(os.path.abspath(__file__))
CATALOGUE = json.load(open(os.path.join(HERE, 'defense_of_the_forest_items.json')))

R = 70.0   # Dota units a cell
T = 40     # ticks a second
MODEL = 'asset.models.props.neutral-loot-bundle'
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


def regen(status, seconds, breaks=True, **mods):
    """A self status of regeneration that ends when its holder is hurt (Dota's salves)."""
    s = {'op': 'status', 'id': status, 'target': 'caster', 'amount': ticks(seconds),
         'polarity': 'positive', 'dispel': True, 'modifiers': mods}
    if breaks:
        s['breakOnDamage'] = True
    return s


# Dota key → our numbers and effects.
#   cost, stock (most, restock seconds; default unlimited), kind, attrs (str, agi, int),
#   mods (item modifiers while carried), effect (extra itemEffect fields), ability (its use).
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
}

# Lines that must say what our version does where it differs from the catalogue's.
TEXT = {
    'tango': 'Restores health over time.',
    'branches': 'Grants all attributes.',
    'dust': 'Reveals and slows invisible foes nearby.',
}

# Our tab ids (the shop panel's, D207) by the catalogue's tab keys.
TAB = {'consumables': 'supplies', 'attributes': 'attributes', 'weapons_armor': 'gear', 'misc': 'trinkets',
       'secretshop': 'hidden-hollow', 'basics': 'charms', 'support': 'hearth', 'magics': 'sorcery',
       'defense': 'shells', 'weapons': 'stingers', 'artifacts': 'relics', 'upgrades': 'upgrades'}


def built():
    """(tab key, catalogue entry, mechanics) of every item with its numbers, in shop order."""
    for tab in CATALOGUE['tabs']:
        for entry in tab['items']:
            m = MECHANICS.get(entry['dota'])
            if m:
                yield tab, entry, m


def item_id(slug):
    return f'item.lanes.{slug}'


def files(out, text):
    """Adds the shop's items, their abilities, texts and the attribute library."""
    attributes = {}
    for tab, entry, m in built():
        slug = entry['slug']
        iid = item_id(slug)
        icon = f'asset.icons.defense-of-the-forest.item-{slug}'
        effect = {'type': m.get('kind', 'equipment')}
        if effect['type'] == 'equipment':
            effect.update({'damage': 0, 'armor': 0, 'maxHp': 0})
        else:
            effect['heal'] = 0
        effect.update(m.get('effect', {}))
        if m.get('mods'):
            effect['modifiers'] = m['mods']
        if 'ability' in m:
            aid = f'ability.lanes.item-{slug}'
            ability = dict({'id': aid}, **m['ability'])
            ability['presentation'] = {'icon': icon, 'animations': {'prepare': 'attack', 'release': 'attack',
                                                                    'recover': 'idle', 'fallback': 'idle'},
                                   'effects': []}
            for op in ability['onRelease']:
                if op['op'] == 'status':
                    op.setdefault('dispel', op.get('polarity') == 'negative')
            out[f'abilities/items/{slug}.json'] = ability
            effect['abilities'] = [aid]
            text[f'{aid}.name'] = entry.get('active', entry['name']).split(' / ')[0]
            text[f'{aid}.description'] = TEXT.get(entry['dota'], entry['description'])
        out[f'items/shop/{TAB[tab["key"]]}/{slug}.json'] = {
            'id': iid, 'model': MODEL, 'icon': icon, 'stackLimit': 1, 'behaviors': {}, 'itemEffect': effect}
        text[f'{iid}.name'] = entry['name']
        text[f'{iid}.description'] = TEXT.get(entry['dota'], entry['description'])
        if m.get('attrs'):
            attributes[iid] = m['attrs']
    for tab in CATALOGUE['tabs']:
        text[f'shop-tab.{TAB[tab["key"]]}'] = tab['name']
    lines = ['-- The attributes the shop\'s items give (D207), by item: strength, agility, intelligence.',
             '-- Written by tools/maps/defense_of_the_forest_items.py.', 'return {']
    lines += [f'  ["{iid}"] = {{{s}, {a}, {i}}},' for iid, (s, a, i) in sorted(attributes.items())]
    lines.append('}')
    out['scripts/dotf/items.lua'] = '\n'.join(lines) + '\n'


def wares(secret):
    """The wares of a home shop (every tab but the hidden one) or a secret shop."""
    out = []
    for tab, entry, m in built():
        if (tab['key'] == 'secretshop') != secret:
            continue
        most, every = m.get('stock', (None, None))
        most, restock = (most, ticks(every)) if most else UNLIMITED
        price = [{'item': 'item.nectar', 'amount': m['cost']}] if m['cost'] else []
        out.append({'item': item_id(entry['slug']), 'price': price, 'stock': most,
                    'restockTicks': restock, 'tab': TAB[tab['key']]})
    return out
