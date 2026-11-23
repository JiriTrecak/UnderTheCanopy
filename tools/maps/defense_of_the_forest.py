"""Authors Defense of the Forest (D198), a lane map for up to sixteen heroes (eight a side) in the Enchanted
Forest, through the editor's MCP tools: its terrain, starts, towers, camps and regions are
ordinary editable map content, its own units, buildings and items are the map package's
game data (layered over the base), and its rules are its Lua script (mission.lua).

The map (448 cells, x east, z south, playable 32–416, mirrored west and east):
- each side's base on a plateau (level 2) with three ramps, its Heart (vital: lose it and
  the side is out), two Heart towers, a fountain and a shop;
- three lanes: the Root Road along the north edge, the Ford straight across the middle,
  the Lily Walk under the lily lake in the south; three towers a lane a side;
- a shallow river down the middle in its valley, from the River Queen's pool at its head
  into the lily lake, two glow wells in it;
- four jungles between the lanes, three camps each.

Odd seats play West (team 1), even East (team 2), up to eight a side; the map's own players 17 (the West
colony, ants) and 18 (the East colony, beetles) own the towers, Hearts and lane creeps.

Run with your own server up (`CANOPY_MCP_PORT=7465 ./target/release/canopy mcp --data "$PWD"`):
`CANOPY_MCP_PORT=7465 python3 tools/maps/defense_of_the_forest.py`. It removes and recreates
the map. Once a map ships, the package is its only source of truth (skill canopy-campaign):
this script records how it was blocked out."""
import json, math, os, shutil, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mcp
import defense_of_the_forest_items as shop

M = 'defense-of-the-forest'
NAME = 'Defense of the Forest'
SIZE = 448
C = SIZE / 2
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PACKAGE = os.path.join(ROOT, 'base', 'maps', 'skirmish', M + '.utcm')
D = f'maps/skirmish/{M}.utcm/map.json'

# ---------------------------------------------------------------------------------------
# Geometry: the west half is authored; the east is its mirror.


def mx(p):
    """A unit's or region's mirror (cells)."""
    return [SIZE - p[0], p[1]]


def bx(p):
    """A building's mirror on the 2-cell building lattice."""
    return [SIZE - 1 - p[0], p[1]]


def mz(p):
    return [p[0], SIZE - p[1]]


def blob(cx, cz, rx, rz, n=24, wobble=0.06, seed=0):
    out = []
    for k in range(n):
        a = k / n * math.tau
        w = 1 + wobble * math.sin(a * 3 + seed) * math.cos(a * 2 + seed * 0.7)
        out.append([round(cx + math.cos(a) * rx * w, 2), round(cz + math.sin(a) * rz * w, 2)])
    return out


BASE = blob(78, 224, 50, 62, wobble=0.04, seed=1)
# Lanes, west half, as corridors of open ground (centre lines).
NORTH = [[96, 176], [96, 158], [98, 120], [106, 86], [150, 66], [224, 62]]
MIDDLE = [[116, 224], [224, 224]]
SOUTH = [mz(p) for p in NORTH]
# Heights (DotA's three): the river valley on level 1, the lanes and jungles on level 2, the
# bases and the large camps' knolls on level 3.
# The jungle west of the river, north of the middle lane (the others are its mirrors): open
# ground thick with trees (the dressing's, which block), a clearing at each camp, narrow ways
# between them, the lanes and the river's ramps.
CLEARINGS = [([140, 128], 11), ([182, 128], 11), ([152, 176], 14), ([176, 160], 10), ([118, 148], 9)]
KNOLL = [152, 176]          # the large camp stands on it; its ramp faces west
KNOLL_RAMP = [139, 176]
JUNGLE_WAYS = [[[132, 214], [128, 186], [128, 176]], [[140, 128], [128, 166]], [[140, 128], [112, 108]],
               [[140, 128], [182, 128]], [[182, 128], [186, 72]], [[182, 128], [194, 156], [198, 170]],
               # the hidden shop's ways (mirrored north they are plain jungle paths)
               [[176, 160], [196, 166]], [[176, 160], [170, 186], [164, 212]],
               # the pull camp by the side lane
               [[118, 148], [140, 128]], [[118, 148], [104, 150]]]
# The river valley: the River Queen's pool at its head (open only to the river), the channel, the
# lily lake's basin; ramps down from the mid lane (both banks), each jungle and the lake shore.
PIT = [224, 122]
HOLLOW = PIT
RIVER_RAMPS = [[203, 224], [203, 170], [203, 278]]
BROOK = [[224, 150], [222, 176], [226, 224], [222, 272], [226, 300], [224, 322]]
LAKE_BASIN = (224, 340, 50, 25)
LAKE_SHALLOW = blob(224, 338, 38, 12, wobble=0.08, seed=4)
LAKE_DEEP = blob(224, 339, 22, 7, wobble=0.1, seed=5)
SURFACE = 3.4   # the river's surface: 0.4 m over the valley floor (level 1, 3 m)

# Regions: lanes' waypoints west to east, spawn points, Hearts, fountains, wells.
REGIONS = {
    'w-north': ([96, 150], 6), 'n-a': ([104, 88], 8), 'n-b': ([224, 62], 8),
    'w-mid': ([140, 224], 6), 'm-b': ([224, 224], 8),
    'w-south': ([96, 298], 6), 's-a': ([104, 360], 8), 's-b': ([224, 386], 8),
    'w-heart': ([66, 224], 10), 'w-fountain': ([52, 224], 6),
    'well-n': ([224, 176], 3), 'well-s': ([224, 272], 3),
}
for key, ((x, z), r) in list(REGIONS.items()):
    if key.startswith('w-'):
        REGIONS['e-' + key[2:]] = (mx([x, z]), r)
REGIONS['n-c'] = (mx(REGIONS['n-a'][0]), 8)
REGIONS['s-c'] = (mx(REGIONS['s-a'][0]), 8)

# Buildings, west (centres on the lattice).
HEART = [66.5, 224.5]
TOWERS = [[73.5, 205.5], [73.5, 243.5],            # by the Heart
          [95.5, 177.5], [117.5, 225.5], [95.5, 271.5],   # the gates
          [99.5, 121.5], [159.5, 225.5], [99.5, 327.5],   # inner
          [141.5, 73.5], [191.5, 225.5], [141.5, 375.5]]  # outer
# Two barracks a lane behind its last tower, flanking the base's way to its ramp (8 by 8).
BARRACKS = {('n', 'melee'): [95.5, 185.5], ('n', 'ranged'): [79.5, 177.5],
            ('m', 'melee'): [105.5, 213.5], ('m', 'ranged'): [105.5, 235.5],
            ('s', 'melee'): [95.5, 261.5], ('s', 'ranged'): [79.5, 269.5]}
FOUNTAIN = [42.5, 224.5]
SHOP = [52.5, 202.5]
TAVERN = [52.5, 246.5]
SEATS = [[x, z] for z in (214, 220, 228, 234) for x in (50, 56)]   # eight a side around the fountain
# The secret shops (Dota's): each side's own, in its offlane's jungle by the river, near its middle
# lane's outer tower: the West's in the north jungle, the East's in the south one.
SECRET_SHOPS = {'west': [176.5, 160.5], 'east': [270.5, 288.5]}   # on the building lattice

# Camps: (id, home, [(definition, dx, dz)], tier), west-north jungle; the others mirrored.
SMALL = [('unit.neutral.capling', -2, 0), ('unit.neutral.capling', 2, 0), ('unit.neutral.thorn-slinger', 0, 2)]
MEDIUM = [('unit.neutral.bloom-witch', 0, 0), ('unit.neutral.twigcaster', -2, 2), ('unit.neutral.twigcaster', 2, 2)]
LARGE = [('unit.neutral.briar-hulk', -2, 0), ('unit.neutral.nest-mother', 2, 0), ('unit.neutral.briar-hulk', 0, 3)]
CAMPS = [('small', [140, 128], SMALL, 'easy'), ('medium', [182, 128], MEDIUM, 'medium'),
         ('large', [152, 176], LARGE, 'hard'), ('pull', [118, 148], MEDIUM, 'medium')]
BOSS = ('river-queen', HOLLOW, [('unit.lanes.river-queen', 0, 0)], 'hard')

# ---------------------------------------------------------------------------------------
# The map's own game data (D198): written into the package as files.

HEROES = {'unit.ants.queen': 'units/ants/heroes/queen.json', 'unit.ants.royal-alchemist': '',
          'unit.ants.marshal': '', 'unit.beetles.hornbreaker': '', 'unit.beetles.forgemaster': '',
          'unit.beetles.coilkeeper': ''}
NECTAR = 'item.nectar'

# Dota 2's numbers (patch 7.42, D206). Heroes climb its 30 levels; a level row holds only a
# hero's base (120 health, 75 mana, its base damage and armour, a 1.7 s attack), and the
# script's strength, agility and intelligence add the rest as Dota's attributes do.
DOTA_XP = [0, 250, 650, 1200, 2000, 2850, 3775, 4825, 5975, 7200, 8500, 9875, 11325, 12850, 14450,
           16125, 17875, 19700, 21600, 23600, 25800, 28200, 30800, 33600, 36600, 40600, 45600,
           51600, 58600, 66600]
# A hero's base damage and armour (its attributes come from the script's table).
HERO_BASE = {'unit.lanes.reaver': (31, 1), 'unit.lanes.thornblade': (25, 0), 'unit.lanes.arcwright': (22, 0),
             'unit.lanes.root-seer': (20, 1), 'unit.lanes.herald': (18, 1), 'unit.lanes.shellwarden': (27, 3),
             'unit.ants.marshal': (28, 1), 'unit.ants.queen': (20, 0), 'unit.ants.royal-alchemist': (18, 0),
             'unit.beetles.coilkeeper': (21, 0), 'unit.beetles.forgemaster': (22, 0),
             'unit.beetles.hornbreaker': (30, 2)}


def dota_hero(hero):
    """What turns a hero into a Dota hero: its 30 level rows, six item slots, no bounty
    (the script pays for hero kills)."""
    damage, armor = HERO_BASE[hero]
    rows = [{'experience': xp, 'maxHp': 120, 'damage': damage, 'armor': armor, 'maxMana': 75,
             'cooldownTicks': 68, 'healthRegenPerSecond': 0.5, 'manaRegenPerSecond': 0.0} for xp in DOTA_XP]
    return {'body': {'maxHp': 120, 'armor': armor, 'armorType': 'hero'}, 'bounty': [],
            'behaviors': {'progression': {'experienceRadius': 20, 'levels': rows},
                          'inventory': {'slots': 6},
                          'combat': {'damage': damage, 'cooldownTicks': 68},
                          'abilities': {'maxMana': 75, 'manaRegenPerSecond': 0.0}}}


def merge(a, b):
    """`b` over `a`, objects merged and lists replaced (as packages layer)."""
    out = dict(a)
    for k, v in b.items():
        out[k] = merge(out[k], v) if isinstance(v, dict) and isinstance(out.get(k), dict) else v
    return out


def nectar(n):
    return [{'item': NECTAR, 'amount': n}]


# A Heart is only a Heart: no storage, training, supply, heroes or tunnels of its race's hall.
HEART_ONLY = {'behaviors': {'storage': None, 'production': None}, 'supplyProvided': None,
              'heroCapacity': None, 'tunnel': None}




def base_value(definition, key, default):
    """A field of a base game definition."""
    import glob
    for f in glob.glob(os.path.join(ROOT, 'base', '**', '*.json'), recursive=True):
        if '.utcm' in f or '.utcc' in f:
            continue
        try:
            d = json.load(open(f))
        except ValueError:
            continue
        if isinstance(d, dict) and d.get('id') == definition:
            return d.get(key, default)
    return default


def base_document(definition):
    """A base game document (unit, ability, …) by id."""
    import glob
    for f in glob.glob(os.path.join(ROOT, 'base', '**', '*.json'), recursive=True):
        if '.utcm' in f or '.utcc' in f:
            continue
        try:
            d = json.load(open(f))
        except ValueError:
            continue
        if isinstance(d, dict) and d.get('id') == definition:
            return d
    raise KeyError(definition)


def ranked(ability, params):
    """`ability` with more ranks for this map: `params` names each rank parameter with the
    pointer of the number it replaces (or None for one the ability already has) and its
    value at every rank."""
    d = json.loads(json.dumps(base_document(ability)))
    n = len(next(iter(params.values()))[1])
    ranks = [dict(d['ranks'][min(i, len(d['ranks']) - 1)]) for i in range(n)]
    for name, (pointer, values) in params.items():
        for i, v in enumerate(values):
            ranks[i][name] = v
        if pointer:
            keys = pointer.strip('/').split('/')
            node = d
            for k in keys[:-1]:
                node = node[int(k)] if isinstance(node, list) else node[k]
            last = keys[-1]
            if len(keys) > 1 and keys[-2] == 'modifiers':
                # A status's ranked modifier: `rankedModifiers`, merged over `modifiers`.
                parent = d
                for k in keys[:-2]:
                    parent = parent[int(k)] if isinstance(parent, list) else parent[k]
                del parent['modifiers'][last]
                if not parent['modifiers']:
                    del parent['modifiers']
                parent.setdefault('rankedModifiers', {})[last] = {'rankParameter': name}
            elif isinstance(node, list):
                node[int(last)] = {'rankParameter': name}
            else:
                node[last] = {'rankParameter': name}
    d['ranks'] = ranks
    return d


# The map's own heroes: bodies of the base game with kits of its abilities, ranked for heroes.
# (hero id, body, levels like, size against the body, [(ability, rank params)]: three basics and
# an ultimate; params None keeps the ability's own ranks)
NEW_HEROES = [
    ('unit.lanes.reaver', 'unit.ants.reaver-queen', 'unit.ants.marshal', 1.1, [
        ('ability.ants.rampage', {'damage': ('/onRelease/0/amount', [70, 110, 150])}),
        ('ability.ants.devour', {'heal': ('/onRelease/1/amount', [200, 300, 400]),
                                 'bite': ('/onRelease/0/digestion/damage', [25, 35, 45])}),
        ('ability.ants.royal-presence', {'haste': ('/onRelease/0/modifiers/attackSpeedPermille', [100, 150, 200])}),
        ('ability.ants.molt', {'renew': ('/onRelease/0/scale/permille', [350, 550])}),
    ]),
    ('unit.lanes.thornblade', 'unit.ants.thornblade', 'unit.ants.marshal', 1.5, [
        ('ability.ants.agony', {'linger': (None, [240, 400, 560])}),
        ('ability.ants.panic', {'fear': ('/onRelease/0/amount', [80, 110, 140]),
                                'heroFear': ('/onRelease/0/heroDuration', [40, 55, 70])}),
        ('ability.ants.giant-killer', {'bonus': (None, [15, 25, 35])}),
        ('ability.ants.mark-prey', None),
    ]),
    ('unit.lanes.arcwright', 'unit.beetles.arcwright', 'unit.ants.royal-alchemist', 1.35, [
        ('ability.beetles.arc-surge', {'hits': (None, [3, 5, 7]), 'damage': (None, [55, 75, 95])}),
        ('ability.beetles.static-field', {'damage': (None, [10, 15, 20]), 'slow': (None, [-250, -350, -450])}),
        ('ability.beetles.mend', {'heal': (None, [110, 160, 210])}),
        ('ability.beetles.broadside', {'blast': ('/onRelease/0/amount', [240, 360])}),
    ]),
    ('unit.lanes.root-seer', 'unit.neutral.root-seer', 'unit.ants.royal-alchemist', 1.2, [
        ('ability.core.holy-light-lite', {'heal': (None, [100, 170, 240]), 'damage': (None, [50, 85, 120]),
                                          'mana': (None, [25, 35, 45]), 'range': (None, [6, 6, 6]),
                                          'cooldownTicks': (None, [200, 180, 160])}),
        ('ability.ants.spore-cloud', {'drag': ('/onRelease/0/modifiers/attackSpeedPermille', [-300, -400, -500])}),
        ('ability.ants.fungus-circle', {'bloom': ('/onRelease/0/amount', [10, 15, 20]),
                                        'bloom2': ('/onRelease/1/amount', [10, 15, 20])}),
        ('ability.beetles.bulwark-pulse', {'shield': (None, [200, 300])}),
    ]),
    ('unit.lanes.herald', 'unit.ants.banneret', 'unit.ants.royal-alchemist', 1.4, [
        ('ability.ants.trail', {'stride': ('/onRelease/0/modifiers/moveSpeedPermille', [250, 350, 450])}),
        ('ability.ants.alarm', {'fury': ('/onRelease/0/modifiers/damagePermille', [200, 275, 350])}),
        ('ability.ants.frenzy', {'rage': ('/triggers/0/operations/0/modifiers/damagePermille', [40, 60, 80])}),
        ('ability.ants.guard', None),
    ]),
    ('unit.lanes.shellwarden', 'unit.beetles.warden', 'unit.ants.marshal', 1.35, [
        ('ability.beetles.barrier-field', {'upkeep': (None, [2, 1, 1])}),
        ('ability.beetles.lock-shields', {'armor': (None, [4, 7, 10]), 'pierce': (None, [700, 550, 400])}),
        ('ability.beetles.armor-breaker', {'armor': (None, [-2, -3, -4])}),
        ('ability.beetles.furnace-plating', None),
    ]),
]
NEW_HERO_TEXT = {
    'unit.lanes.reaver': ('The Reaver', 'Brawler. Charges in, swallows prey, sheds its wounds.'),
    'unit.lanes.thornblade': ('Thornblade', 'Assassin. Poisons, scatters and hunts the mighty.'),
    'unit.lanes.arcwright': ('Arcwright', 'Caster. Chains lightning, slows, shells from afar.'),
    'unit.lanes.root-seer': ('Root Seer', 'Support. Heals, slows the foe, shields friends.'),
    'unit.lanes.herald': ('The Herald', 'Support. Lays swift trails, rallies and drives the swarm.'),
    'unit.lanes.shellwarden': ('Shellwarden', 'Tank. Walls off arrows, locks its shell, cracks armor.'),
}


def binding_ai(ability):
    """How the base game's units let the AI cast `ability` (the first that binds it)."""
    import glob
    for f in sorted(glob.glob(os.path.join(ROOT, 'base', 'units', '**', '*.json'), recursive=True)):
        d = json.load(open(f))
        for x in (d.get('behaviors') or {}).get('abilities', {}).get('bindings', []) or []:
            if x['ability'] == ability and x.get('ai'):
                return x['ai']
    return {'preference': 'enemy', 'intervalTicks': 20}


def heroes_of_its_own(files):
    hotkeys = ['Q', 'W', 'E', 'R']
    for hero, body, like, scale, kit in NEW_HEROES:
        b = base_document(body)
        model = base_document(like)
        bindings = []
        for i, (ability, params) in enumerate(kit):
            if params:
                doc = ranked(ability, params)
                files[f'abilities/{ability.split(".")[-1]}.json'] = doc
                count = len(doc['ranks'])
            else:
                count = len(base_document(ability)['ranks'])
            levels = [1, 3, 5, 7][:count] if i < 3 else [6, 8, 10][:count]
            ai = binding_ai(ability)
            bindings.append({'id': ability.split('.')[-1], 'ability': ability, 'initialRank': 0,
                             'controls': ['player', 'ai', 'scenario'],
                             'command': {'hotkey': hotkeys[i], 'column': i + 1},
                             'learning': {'requiredLevels': levels}, 'ai': ai})
        mb = model['behaviors']
        levels = mb['progression']['levels']
        combat = dict(b['behaviors']['combat'])
        combat['damage'] = levels[0]['damage']
        combat['damageType'] = 'hero'
        combat['cooldownTicks'] = levels[0]['cooldownTicks']
        files[f'units/heroes/{hero.split(".")[-1]}.json'] = {
            'id': hero, 'base': body, 'hero': True, 'selectionClass': 'army',
            'body': {'maxHp': levels[0]['maxHp'], 'armor': levels[0]['armor'], 'armorType': 'hero'},
            'vision': 18, 'creation': None, 'supplyCost': 0, 'level': 1, 'bounty': nectar(150),
            'modelScale': round(base_value(body, 'modelScale', 1.0) * scale, 3),
            'behaviorSets': ['behavior-set.ground-army'],
            'behaviors': {'progression': mb['progression'], 'inventory': mb['inventory'], 'combat': combat,
                          'movement': {'speed': 8},
                          'abilities': {'maxMana': levels[0]['maxMana'],
                                        'manaRegenPerSecond': levels[0]['manaRegenPerSecond'],
                                        'bindings': bindings}}}
        path = f'units/heroes/{hero.split(".")[-1]}.json'
        files[path] = merge(files[path], dota_hero(hero))


# The forest heroes (2026-11-22): 24 heroes in the image of the best-known MOBA heroes, each
# with its own name, a Tripo model of its own and four abilities of its own. The roster is
# tools/maps/dotf_heroes.json; each hero's kit tools/maps/dotf_heroes/<key>.json:
#   {"body": a base hero unit it inherits the rest from, "base": [damage, armour],
#    "combat": combat overrides (range, projectile, attack timing), "speed": move speed,
#    "modelScale": its size, "attributes": {"primary", "str": [base, gain], "agi", "int"},
#    "abilities": [the Q, W, E, R ability ids], "ai": {ability id: binding ai}}
# Its abilities and effects are the package's own files (abilities/heroes/<key>/,
# effects/heroes/<key>/), its words text/en/hero-<key>.json, its model
# assets/units/lanes-<key> and portrait assets/portraits/units/lanes-<key> once they exist.
ROSTER = os.path.join(ROOT, 'tools', 'maps', 'dotf_heroes.json')
FOREST = []  # the forest heroes with a kit, filled by content()
KITS = os.path.join(ROOT, 'tools', 'maps', 'dotf_heroes')


def forest_heroes(files):
    """The forest heroes' unit definitions, and the script's list of them and their
    attributes (scripts/dotf/forest_heroes.lua). A hero without a kit yet is left out."""
    heroes, lua = [], []
    for h in json.load(open(ROSTER))['heroes']:
        kit_path = os.path.join(KITS, h['key'] + '.json')
        if not os.path.exists(kit_path):
            continue
        kit = json.load(open(kit_path))
        hero = 'unit.lanes.' + h['key']
        HERO_BASE[hero] = tuple(kit['base'])
        bindings = []
        for i, ability in enumerate(kit['abilities']):
            doc = package_document(ability)
            count = len(doc['ranks'])
            levels = [1, 3, 5, 7][:count] if i < 3 else [6, 12, 18][:count]
            bindings.append({'id': ability.split('.')[-1], 'ability': ability, 'initialRank': 0,
                             'controls': ['player', 'ai', 'scenario'],
                             'command': {'hotkey': 'QWER'[i], 'column': i + 1},
                             'learning': {'requiredLevels': levels},
                             'ai': kit.get('ai', {}).get(ability, {'preference': 'enemy', 'intervalTicks': 20})})
        body = base_document(kit['body'])
        combat = merge(dict(body['behaviors']['combat']), kit.get('combat', {}))
        combat['damageType'] = 'hero'
        unit = {'id': hero, 'base': kit['body'], 'hero': True, 'selectionClass': 'army',
                'vision': 18, 'creation': None, 'supplyCost': 0, 'level': 1,
                'modelScale': kit.get('modelScale', 1.0),
                'behaviorSets': ['behavior-set.ground-army'],
                'behaviors': {'progression': body['behaviors']['progression'],
                              'inventory': body['behaviors'].get('inventory') or {'slots': 6},
                              'combat': combat, 'movement': {'speed': kit.get('speed', 8)},
                              'abilities': {'maxMana': 75, 'manaRegenPerSecond': 0.0, 'bindings': bindings}}}
        if os.path.isdir(os.path.join(PACKAGE, 'assets', 'units', 'lanes-' + h['key'])):
            unit['model'] = 'asset.models.units.lanes-' + h['key']
            unit['presentation'] = merge(body.get('presentation') or {}, kit.get('presentation', {}))
        if os.path.isdir(os.path.join(PACKAGE, 'assets', 'portraits', 'units', 'lanes-' + h['key'])):
            unit['icon'] = 'asset.portraits.units.lanes-' + h['key']
        files[f'units/heroes/{h["key"]}.json'] = merge(unit, dota_hero(hero))
        heroes.append(hero)
        a = kit['attributes']
        lua.append(f'    ["{hero}"] = {{primary = "{a["primary"]}", str = {{{a["str"][0]}, {a["str"][1]}}}, '
                   f'agi = {{{a["agi"][0]}, {a["agi"][1]}}}, int = {{{a["int"][0]}, {a["int"][1]}}}}},')
    files['scripts/dotf/forest_heroes.lua'] = (
        '-- The forest heroes in the hero pick, and their attributes (D206).\n'
        '-- Written by tools/maps/defense_of_the_forest.py from tools/maps/dotf_heroes/.\n'
        'return {\n  heroes = {\n' + ''.join(f'    "{x}",\n' for x in heroes) + '  },\n'
        '  attributes = {\n' + '\n'.join(lua) + ('\n' if lua else '') + '  },\n}\n')
    return heroes


def package_document(definition):
    """A document of the map's own package by id (its abilities and the like)."""
    import glob
    for f in glob.glob(os.path.join(PACKAGE, '**', '*.json'), recursive=True):
        try:
            d = json.load(open(f))
        except ValueError:
            continue
        if isinstance(d, dict) and d.get('id') == definition:
            return d
    return base_document(definition)


# The Elder Sigil and Elder Scale (D212): every hero's ultimate (the sigil) and first ability
# (the scale) have an awakened version, cast while the hero holds the upgrade: its blows,
# heals and shields 40% stronger, its cooldown 30% shorter.
UPGRADES = (('sigil', -1), ('scale', 0))
AWAKENED_POWER = 1.4
AWAKENED_COOLDOWN = 0.7


def awakened(doc):
    """The awakened copy of an ability document."""
    d = json.loads(json.dumps(doc))
    d['id'] = doc['id'] + '-awakened'
    grown, quicker = set(), set()

    def grow(holder, key):
        v = holder.get(key)
        if isinstance(v, dict) and 'rankParameter' in v:
            grown.add(v['rankParameter'])
        elif isinstance(v, int) and not isinstance(v, bool) and v > 0:
            holder[key] = round(v * AWAKENED_POWER)

    def walk(ops):
        for op in ops or []:
            if op.get('op') == 'branch':
                walk(op['then'])
                walk(op['else'])
            elif op.get('op') in ('damage', 'heal', 'drain'):
                grow(op, 'amount')
            elif op.get('op') == 'status':
                grow(op, 'shield')
                if isinstance(op.get('periodic'), dict):
                    grow(op['periodic'], 'damage')

    walk(d.get('onRelease'))
    walk((d.get('persistent') or {}).get('pulse'))
    walk(d.get('statuses'))
    for t in d.get('triggers') or []:
        walk(t['operations'])
    cooldown = d['cast']['cooldown']['ticks']
    if isinstance(cooldown, dict):
        quicker.add(cooldown['rankParameter'])
    elif cooldown:
        d['cast']['cooldown']['ticks'] = round(cooldown * AWAKENED_COOLDOWN)
    for r in d['ranks']:
        for k in grown:
            if isinstance(r.get(k), (int, float)) and r[k] > 0:
                r[k] = round(r[k] * AWAKENED_POWER)
        for k in quicker:
            if isinstance(r.get(k), (int, float)):
                r[k] = round(r[k] * AWAKENED_COOLDOWN)
    return d


def awaken_heroes(files, text):
    """Upgrades on every hero's bindings, and the awakened abilities they cast."""
    names = json.load(open(os.path.join(ROOT, 'base', 'text', 'en', 'abilities.json')))
    import glob
    for f in glob.glob(os.path.join(PACKAGE, 'text', 'en', 'hero-*.json')):
        names.update(json.load(open(f)))
    for hero in list(HEROES) + [h for h, *_ in NEW_HEROES] + FOREST:
        short = hero.split('.')[-1]
        own = f'units/heroes/{short}.json'
        if own in files:
            bindings = files[own]['behaviors']['abilities']['bindings']
        else:
            bindings = json.loads(json.dumps(base_document(hero)['behaviors']['abilities']['bindings']))
            files[f'units/bounty/{short}.json']['behaviors']['abilities']['bindings'] = bindings
        for by, index in UPGRADES:
            binding = bindings[index]
            ability = binding['ability']
            path = f'abilities/{ability.split(".")[-1]}.json'
            doc = files.get(path) or package_document(ability)
            up = awakened(doc)
            files[f'abilities/awakened/{up["id"].split(".")[-1]}.json'] = up
            binding['upgrades'] = [{'by': by, 'ability': up['id']}]
            text[f'{up["id"]}.name'] = 'Awakened ' + names.get(f'{ability}.name', doc.get('name', ''))
            text[f'{up["id"]}.description'] = names.get(f'{ability}.description', doc.get('description', ''))


# Dota's Attribute Bonus (7.33; from level 2 since 7.38): a level spent on it gives +2 to
# strength, agility and intelligence, seven times, at hero levels 2, 4, … 14. The ability
# does nothing itself (0 evasion: the smallest valid passive); the script adds two
# per rank to each attribute (attributes() in mission.lua). It is learned from the hero's
# skills menu only: the binding has no command, so no button on the card. No AI control
# yet: the hero AI would learn it before its spells.
ATTRIBUTE_BONUS = 'ability.lanes.attribute-bonus'
ATTRIBUTE_BONUS_LEVELS = [2, 4, 6, 8, 10, 12, 14]


def attribute_bonus(files, text):
    """The Attribute Bonus passive, and its binding last on every hero's list."""
    files['abilities/heroes/attribute-bonus.json'] = {
        'id': ATTRIBUTE_BONUS, 'activation': 'passive',
        'targeting': {'kind': 'self', 'alive': True, 'visible': True, 'relations': ['ally'],
                      'allowSelf': True, 'range': 0, 'outOfRange': 'reject'},
        'cast': {'prepareTicks': 0, 'recoverTicks': 0,
                 'cost': {'resource': 'mana', 'amount': 0, 'commit': 'release'},
                 'cooldown': {'ticks': 0, 'start': 'release', 'scope': 'ability'},
                 'cancelBeforeRelease': 'refund',
                 'revalidateAtRelease': ['caster', 'target', 'range', 'visibility', 'relationship']},
        'onRelease': [], 'ranks': [{} for _ in ATTRIBUTE_BONUS_LEVELS], 'combatModifiers': {'evasionPermille': 0},
        'presentation': {'icon': 'asset.icons.defense-of-the-forest.attribute-bonus',
                         'animations': {'prepare': 'idle', 'release': 'idle', 'recover': 'idle',
                                        'fallback': 'idle'},
                         'effects': []}}
    text[f'{ATTRIBUTE_BONUS}.name'] = 'Attribute Bonus'
    text[f'{ATTRIBUTE_BONUS}.description'] = '+2 to all attributes.'
    for hero in list(HEROES) + [h for h, *_ in NEW_HEROES] + FOREST:
        short = hero.split('.')[-1]
        unit = files.get(f'units/heroes/{short}.json') or files[f'units/bounty/{short}.json']
        unit['behaviors']['abilities']['bindings'].append({
            'id': 'attribute-bonus', 'ability': ATTRIBUTE_BONUS, 'initialRank': 0,
            'controls': ['player', 'ai', 'scenario'],
            'learning': {'requiredLevels': ATTRIBUTE_BONUS_LEVELS}})


# Each hero player's courier (D214), as Dota's: it flies, carries six items and fetches the
# stash home from the Home Market to its hero; Speed Burst as Dota's (+50 % for 6 seconds).
# The courier flies like the ants' Winglancer; its own model is the satchel moth.
COURIER_BODY = 'unit.ants.winglancer'
# Sides whose towers have their own model yet, and where their crew stands (metres).
GUARD_TOWERS = {'west': 2.75, 'east': 3.73}


def own_model(definition, side, kind):
    """The map's own model of a side's barracks or fort (Tripo, tools/buildings/dotf_buildings.py)
    once it exists; the race building's effects belong to the race's model."""
    name = f'lanes-{side}-{kind}'
    if os.path.isdir(os.path.join(PACKAGE, 'assets', 'buildings', name)):
        definition.update(model='asset.models.buildings.' + name, presentation={'effects': []})


def courier_ability(name, release, cooldown=0, recover=4):
    icon = f'asset.icons.defense-of-the-forest.courier-{name}'
    return {'id': f'ability.lanes.courier-{name}', 'activation': 'targeted', 'ranks': [{}],
            'targeting': {'kind': 'self', 'relations': ['ally'], 'allowSelf': True, 'alive': True,
                          'visible': True, 'range': 0, 'outOfRange': 'reject'},
            'cast': {'prepareTicks': 0, 'recoverTicks': recover,
                     'cost': {'resource': 'mana', 'amount': 0, 'commit': 'release'},
                     'cooldown': {'ticks': cooldown * 40, 'start': 'release', 'scope': 'ability'},
                     'cancelBeforeRelease': 'refund',
                     'revalidateAtRelease': ['caster', 'target', 'range', 'visibility', 'relationship']},
            'onRelease': release,
            'presentation': {'icon': icon, 'animations': {'prepare': 'idle', 'release': 'idle', 'recover': 'idle',
                                                          'fallback': 'idle'}, 'effects': []}}


def couriers(files, text):
    abilities = [
        ('deliver', 'Deliver', 'Fetches your stash and carries it to your hero.',
         [{'op': 'courier', 'target': 'caster', 'amount': 1, 'task': 'deliver'}], 0, 'D'),
        ('home', 'Return Home', 'Flies back to the Home Market.',
         [{'op': 'courier', 'target': 'caster', 'amount': 1, 'task': 'home'}], 0, 'R'),
        ('burst', 'Speed Burst', 'Flies much faster for a moment.',
         [{'op': 'status', 'id': 'burst', 'target': 'caster', 'amount': 240, 'polarity': 'positive',
           'dispel': False, 'modifiers': {'moveSpeedPermille': 500}}], 90, 'B'),
    ]
    bindings = []
    for column, (name, title, line, release, cooldown, key) in enumerate(abilities, 1):
        doc = courier_ability(name, release, cooldown)
        files[f'abilities/courier/{name}.json'] = doc
        text[f'{doc["id"]}.name'] = title
        text[f'{doc["id"]}.description'] = line
        bindings.append({'id': name, 'ability': doc['id'], 'initialRank': 1, 'controls': ['player', 'ai', 'scenario'],
                         'command': {'hotkey': key, 'column': column}})
    files['units/courier.json'] = {
        'id': 'unit.lanes.courier', 'base': COURIER_BODY, 'creation': None, 'supplyCost': 0, 'hero': False,
        'model': 'asset.models.units.lanes-courier', 'modelScale': 0.75,
        'icon': 'asset.portraits.units.lanes-courier',
        'body': {'maxHp': 150, 'armor': 0, 'armorType': 'light'}, 'vision': 6,
        'bounty': nectar(50), 'experienceYield': 0,
        'behaviors': {'combat': None, 'movement': {'speed': 7.5},
                      'inventory': {'slots': 6, 'pickupRange': 1.5, 'stashOnDeath': True},
                      'abilities': {'maxMana': 1, 'manaRegenPerSecond': 0, 'bindings': bindings}}}
    text['unit.lanes.courier.name'] = 'Courier'
    text['unit.lanes.courier.description'] = 'Carries items from the stash to your hero.'


def content():
    files = {}
    setup = {'fort': None, 'hero': None, 'gathering': None, 'inventory': {NECTAR: 600},
             'units': []}
    for race in ('ants', 'beetles'):
        files[f'races/{race}.json'] = {'id': race, 'startingSetup': setup}
    creeps = {'unit.lanes.ant-warrior': ('unit.ants.warrior', 22),
              'unit.lanes.ant-spitter': ('unit.ants.spitter', 30),
              'unit.lanes.beetle-shield': ('unit.beetles.shieldbearer', 22),
              'unit.lanes.beetle-bolter': ('unit.beetles.bolter', 30)}
    # Both sides' creeps, towers and Hearts fight alike: their look is their race's. Health
    # is Dota 2's (Liquipedia, 2026-11): creeps 550 and 300, super 700 and 475, mega 1270
    # and 1015; towers 1800 (tier 1), 2500 (tiers 2 and 3), 2600 (tier 4); barracks 2200
    # and 1300; the Ancient 4500.
    melee = {'body': {'maxHp': 550, 'armor': 2, 'armorType': 'heavy'},
             'behaviors': {'combat': {'damage': 19, 'damageType': 'melee', 'range': 0.4, 'cooldownTicks': 60,
                                      'aggroRange': 10}, 'movement': {'speed': 7}, 'abilities': None}}
    ranged = {'body': {'maxHp': 300, 'armor': 0, 'armorType': 'light'},
              'behaviors': {'combat': {'damage': 21, 'damageType': 'piercing', 'range': 8, 'cooldownTicks': 52,
                                       'aggroRange': 11}, 'movement': {'speed': 7}, 'abilities': None}}
    for cid, (base, bounty) in creeps.items():
        stats = ranged if bounty == 30 else melee
        # Dota's last-hit gold and experience: melee 36 and 57, ranged 47 and 69.
        files[f'units/{cid.split(".")[-1]}.json'] = {'id': cid, 'base': base, 'creation': None,
                                                      'supplyCost': 0, 'bounty': nectar(47 if stats is ranged else 36),
                                                      'experienceYield': 69 if stats is ranged else 57, **stats}
        # The mega of its kind, once every barracks of the enemy has fallen.
        files[f'units/{cid.split(".")[-1]}-mega.json'] = {
            'id': cid + '-mega', 'base': cid, 'bounty': nectar(22 if stats is ranged else 23),
            'experienceYield': 22 if stats is ranged else 25,
            'modelScale': round(base_value(base, 'modelScale', 1.0) * 1.35, 3),
            'body': dict(stats['body'], maxHp=1015 if stats is ranged else 1270,
                         armor=stats['body']['armor'] + 1),
            'behaviors': {'combat': {'damage': stats['behaviors']['combat']['damage'] + 18}}}
        # The elite of its kind, once the enemy's barracks of that lane fall.
        files[f'units/{cid.split(".")[-1]}-elite.json'] = {
            'id': cid + '-elite', 'base': cid, 'bounty': nectar(22 if stats is ranged else 23),
            'experienceYield': 22 if stats is ranged else 25,
            'modelScale': round(base_value(base, 'modelScale', 1.0) * 1.15, 3),
            'body': dict(stats['body'], maxHp=475 if stats is ranged else 700,
                         armor=stats['body']['armor'] + 1),
            'behaviors': {'combat': {'damage': stats['behaviors']['combat']['damage'] + 9}}}
    for side, base in (('west', 'building.ants.barracks'), ('east', 'building.beetles.war-lodge')):
        for role in ('melee', 'ranged'):
            files[f'buildings/{side}-{role}-barracks.json'] = {
                'id': f'building.lanes.{side}-{role}-barracks', 'base': base, 'creation': None, 'upgrade': None,
                'power': None, 'behaviors': {'storage': None, 'production': None, 'research': None},
                'body': {'maxHp': 2200 if role == 'melee' else 1300, 'armor': 15 if role == 'melee' else 9,
                         'armorType': 'structure'}, 'bounty': []}
            own_model(files[f'buildings/{side}-{role}-barracks.json'], side, 'barracks')
    for side, base, crew in (('west', 'building.ants.tower', 'unit.ants.spire-spitter'),
                             ('east', 'building.beetles.hornwatch', 'unit.beetles.hornwatch-gunner')):
        files[f'buildings/{side}-tower.json'] = {
            'id': f'building.lanes.{side}-tower', 'base': base, 'creation': None, 'upgrade': None,
            'power': None, 'body': {'maxHp': 1800, 'armor': 12, 'armorType': 'structure'}, 'bounty': [],
            'garrison': {'crew': f'unit.lanes.{side}-tower-crew'}}
        # The map's own chonky guard towers (Tripo, tools/buildings/dotf_buildings.py): the crew
        # stands on the crown; the race tower's effects belong to its own model.
        if side in GUARD_TOWERS:
            files[f'buildings/{side}-tower.json'].update(
                model=f'asset.models.buildings.lanes-{side}-guard-tower', presentation={'effects': []})
            files[f'buildings/{side}-tower.json']['garrison']['height'] = GUARD_TOWERS[side]
        # The towers further in are sturdier: tiers 2 and 3, and 4 by the Heart.
        for tier, hp, armor in ((2, 2500, 16), (3, 2500, 16), (4, 2600, 21)):
            files[f'buildings/{side}-tower-t{tier}.json'] = {
                'id': f'building.lanes.{side}-tower-t{tier}', 'base': f'building.lanes.{side}-tower',
                'body': {'maxHp': hp, 'armor': armor, 'armorType': 'structure'},
                'garrison': {'crew': f'unit.lanes.{side}-tower-crew-strong'}}
        files[f'units/{side}-tower-crew.json'] = {
            'id': f'unit.lanes.{side}-tower-crew', 'base': crew,
            # Dota's towers: siege damage (full against everyone), about 1.1 shots a second;
            # 90 a shot at tier 1, 172 further in.
            'behaviors': {'combat': {'damage': 90, 'damageType': 'siege', 'range': 10, 'cooldownTicks': 36,
                                     'aggroRange': 11}}}
        files[f'units/{side}-tower-crew-strong.json'] = {
            'id': f'unit.lanes.{side}-tower-crew-strong', 'base': f'unit.lanes.{side}-tower-crew',
            'behaviors': {'combat': {'damage': 172}}}
    for hero in HEROES:
        files[f'units/bounty/{hero.split(".")[-1]}.json'] = dict({'id': hero}, **dota_hero(hero))
    # Neutral camps as Dota's: small (kobolds, trolls), medium (wolves), large (centaurs) and
    # ancient; gold the middle of its range, experience as given.
    for creature, gold, xp in (('capling', 17, 28), ('thorn-slinger', 17, 28), ('bloom-witch', 33, 60),
                               ('twigcaster', 20, 40), ('briar-hulk', 34, 66), ('nest-mother', 64, 90),
                               ('rotwood-ancient', 78, 124)):
        files[f'units/bounty/{creature}.json'] = {'id': f'unit.neutral.{creature}', 'bounty': nectar(gold),
                                                  'experienceYield': xp}
    # Dota's experience: no falloff for neutrals, nothing without a hero near, a hero kill
    # pays 100 + 13% of the victim's experience (up to level 25's), shared by those near.
    files['rules/experience.json'] = {
        'heroRewards': [100 + DOTA_XP[min(level, 24)] * 13 // 100 for level in range(30)],
        'neutralLevelCap': 30, 'neutralMultipliersPermille': [1000] * 30, 'globalFallback': False,
        'soloHeroTierBonusPermille': [0]}
    files['buildings/west-heart.json'] = {'id': 'building.lanes.west-heart', 'base': 'building.ants.great-mound',
                                          'body': {'maxHp': 4500, 'armor': 23}, 'upgrade': None,
                                          **HEART_ONLY}
    own_model(files['buildings/west-heart.json'], 'west', 'fort')
    files['buildings/east-heart.json'] = {'id': 'building.lanes.east-heart', 'base': 'building.beetles.great-bastion',
                                          'body': {'maxHp': 4500, 'armor': 23}, 'upgrade': None,
                                          **HEART_ONLY}
    own_model(files['buildings/east-heart.json'], 'east', 'fort')
    heroes_of_its_own(files)
    FOREST[:] = forest_heroes(files)
    files['buildings/fountain.json'] = {'id': 'building.lanes.fountain', 'base': 'building.neutral.sap-spring',
                                        'restoration': {'radius': 10, 'intervalTicks': 40,
                                                        'healthPermille': 60, 'manaPermille': 60}}
    for iid, bonus, icon in (('item.lanes.glow-of-might', {'damage': 3}, 'asset.icons.item-thornband'),
                             ('item.lanes.glow-of-life', {'maxHp': 60}, 'asset.icons.item-heartseed')):
        files[f'items/{iid.split(".")[-1]}.json'] = {
            'id': iid, 'model': 'asset.models.props.neutral-loot-bundle', 'icon': icon,
            'stackLimit': 1, 'behaviors': {},
            'itemEffect': {'type': 'consumable', 'heal': 0, 'onPickup': True,
                           'permanent': dict({'maxHp': 0, 'damage': 0, 'armor': 0}, **bonus)}}
    # The River Queen, the boss in her pool at the river's head; each time she falls she
    # leaves her Pearl (once, a lethal blow is survived, whole).
    files['units/river-queen.json'] = {
        'id': 'unit.lanes.river-queen', 'base': 'unit.neutral.young-toad',
        'modelScale': round(base_value('unit.neutral.young-toad', 'modelScale', 1.0) * 3.2, 3),
        # Dota's Roshan: 6000 health, 30 armour; the last hit 245 gold (the script pays
        # the team), 400 experience.
        'body': {'maxHp': 6000, 'armor': 30, 'armorType': 'heavy'},
        'dimensions': {'size': 'huge', 'height': 3.5},
        'behaviors': {'combat': {'damage': 65, 'cooldownTicks': 40}}, 'bounty': nectar(245),
        'experienceYield': 400}
    files['items/queens-pearl.json'] = {
        'id': 'item.lanes.queens-pearl', 'base': 'item.phoenix-chrysalis', 'itemTier': 3,
        'itemEffect': {'type': 'equipment', 'damage': 0, 'armor': 0, 'maxHp': 0,
                       'rescue': {'healMaxPermille': 1000, 'invulnerableTicks': 80, 'charges': 1}}}
    text = {
        'unit.lanes.ant-warrior.name': 'Colony Warrior', 'unit.lanes.ant-warrior.description': 'Lane fighter.',
        'unit.lanes.ant-spitter.name': 'Colony Spitter', 'unit.lanes.ant-spitter.description': 'Lane archer.',
        'unit.lanes.beetle-shield.name': 'Colony Shieldbearer', 'unit.lanes.beetle-shield.description': 'Lane fighter.',
        'unit.lanes.beetle-bolter.name': 'Colony Bolter', 'unit.lanes.beetle-bolter.description': 'Lane archer.',
        'building.lanes.west-heart.name': 'Heart of the West', 'building.lanes.west-heart.description': 'Destroy it to win.',
        'building.lanes.east-heart.name': 'Heart of the East', 'building.lanes.east-heart.description': 'Destroy it to win.',
        **{f'building.lanes.{side}-tower{tier}.{k}': v for side, name in (('west', 'Acid Spire'), ('east', 'Hornwatch'))
           for tier in ('', '-t2', '-t3', '-t4') for k, v in (('name', name), ('description', 'Guards the lane.'))},
        **{f'{h}.{k}': v for h, (name, line) in NEW_HERO_TEXT.items() for k, v in (('name', name), ('description', line))},
        'speaker.lanes.forest': 'The Forest',
        'line.defense-of-the-forest.first-blood': 'First blood!',
        'line.defense-of-the-forest.on-the-hunt': 'On the hunt!',
        'line.defense-of-the-forest.feeding-frenzy': 'Feeding frenzy!',
        'line.defense-of-the-forest.apex-predator': 'Apex predator!',
        'line.defense-of-the-forest.west-tower-falls': 'A western spire has fallen.',
        'line.defense-of-the-forest.east-tower-falls': 'An eastern hornwatch has fallen.',
        'line.defense-of-the-forest.west-elite': 'The West marches elite.',
        'line.defense-of-the-forest.east-elite': 'The East marches elite.',
        'line.defense-of-the-forest.west-slays-the-river-queen': 'The West has felled the River Queen!',
        'line.defense-of-the-forest.east-slays-the-river-queen': 'The East has felled the River Queen!',
        'unit.lanes.river-queen.name': 'The River Queen', 'unit.lanes.river-queen.description': 'Queen of the river. Guards her pool.',
        'item.lanes.queens-pearl.name': "The Queen's Pearl",
        'item.lanes.queens-pearl.description': 'Once: survive a lethal blow, fully healed.',
        'building.lanes.west-melee-barracks.name': 'Warrior Nest',
        'building.lanes.west-melee-barracks.description': 'Break it: your melee fighters in this lane turn elite.',
        'building.lanes.west-ranged-barracks.name': 'Spitter Nest',
        'building.lanes.west-ranged-barracks.description': 'Break it: your ranged fighters in this lane turn elite.',
        'building.lanes.east-melee-barracks.name': 'Shield Lodge',
        'building.lanes.east-melee-barracks.description': 'Break it: your melee fighters in this lane turn elite.',
        'building.lanes.east-ranged-barracks.name': 'Bolter Lodge',
        'building.lanes.east-ranged-barracks.description': 'Break it: your ranged fighters in this lane turn elite.',
        'unit.lanes.ant-warrior-mega.name': 'Mega Warrior', 'unit.lanes.ant-warrior-mega.description': 'Lane giant.',
        'unit.lanes.ant-spitter-mega.name': 'Mega Spitter', 'unit.lanes.ant-spitter-mega.description': 'Lane giant.',
        'unit.lanes.beetle-shield-mega.name': 'Mega Shieldbearer', 'unit.lanes.beetle-shield-mega.description': 'Lane giant.',
        'unit.lanes.beetle-bolter-mega.name': 'Mega Bolter', 'unit.lanes.beetle-bolter-mega.description': 'Lane giant.',
        'line.defense-of-the-forest.west-mega': 'The West marches its giants!',
        'line.defense-of-the-forest.east-mega': 'The East marches its giants!',
        'unit.lanes.ant-warrior-elite.name': 'Elite Warrior', 'unit.lanes.ant-warrior-elite.description': 'Lane fighter.',
        'unit.lanes.ant-spitter-elite.name': 'Elite Spitter', 'unit.lanes.ant-spitter-elite.description': 'Lane archer.',
        'unit.lanes.beetle-shield-elite.name': 'Elite Shieldbearer',
        'unit.lanes.beetle-shield-elite.description': 'Lane fighter.',
        'unit.lanes.beetle-bolter-elite.name': 'Elite Bolter', 'unit.lanes.beetle-bolter-elite.description': 'Lane archer.',
        'unit.lanes.west-tower-crew-strong.name': 'Spire Spitter', 'unit.lanes.west-tower-crew-strong.description': 'Spits from the spire.',
        'unit.lanes.east-tower-crew-strong.name': 'Hornwatch Gunner', 'unit.lanes.east-tower-crew-strong.description': 'Fires from the tower.',
        'unit.lanes.west-tower-crew.name': 'Spire Spitter', 'unit.lanes.west-tower-crew.description': 'Spits from the spire.',
        'unit.lanes.east-tower-crew.name': 'Hornwatch Gunner', 'unit.lanes.east-tower-crew.description': 'Fires from the tower.',
        'building.lanes.fountain.name': 'Fountain', 'building.lanes.fountain.description': 'Heals all nearby.',
        'item.lanes.glow-of-might.name': 'Glow of Might', 'item.lanes.glow-of-might.description': '+3 damage, forever.',
        'item.lanes.glow-of-life.name': 'Glow of Life', 'item.lanes.glow-of-life.description': '+60 health, forever.',
        'ui.defense-of-the-forest.next-wave': 'Next wave',
        'option.defense-of-the-forest.mode': 'Game mode',
        'option.defense-of-the-forest.mode.normal': 'Normal',
        'option.defense-of-the-forest.mode.turbo': 'Turbo',
        'stat.defense-of-the-forest.strength': 'Strength',
        'stat.defense-of-the-forest.strength.description': 'Each point: +22 health, +0.1 health regeneration.',
        'stat.defense-of-the-forest.agility': 'Agility',
        'stat.defense-of-the-forest.agility.description': 'Each point: +1/6 armor, +1% attack speed.',
        'stat.defense-of-the-forest.intelligence': 'Intelligence',
        'stat.defense-of-the-forest.intelligence.description': 'Each point: +12 mana, +0.05 mana regeneration.',
        'ui.defense-of-the-forest.pick.title': 'Choose your hero',
        'ui.defense-of-the-forest.pick.random-in': 'Random pick in',
        'ui.defense-of-the-forest.pick.taken': 'Taken',
        'ui.defense-of-the-forest.pick.confirm': 'Pick',
        'ui.defense-of-the-forest.pick.random': 'Random',
        'ui.defense-of-the-forest.pick.team': 'Your team',
        'ui.defense-of-the-forest.pick.choosing': 'Choosing…',
        'ui.defense-of-the-forest.stats.button': 'Scores (Tab)',
        'ui.defense-of-the-forest.stats.title': 'Scores',
        'ui.defense-of-the-forest.stats.tooltip': 'Every hero, their kills and their gear.',
        'option.defense-of-the-forest.heroes': 'Heroes',
        'option.defense-of-the-forest.heroes.choose': 'Choose',
        'option.defense-of-the-forest.heroes.random': 'Random',
        'ui.defense-of-the-forest.stats.record': 'Your record: Games {games} · Wins {wins} · Kills {kills} · Deaths {deaths}',
        'ui.defense-of-the-forest.stats.hero': 'Hero',
        'ui.defense-of-the-forest.stats.level': 'Level',
        'ui.defense-of-the-forest.stats.kills': 'Kills',
        'ui.defense-of-the-forest.stats.deaths': 'Deaths',
        'ui.defense-of-the-forest.stats.nectar': 'Nectar',
        'ui.defense-of-the-forest.stats.items': 'Items',
       
        'ui.defense-of-the-forest.west': 'West',
        'ui.defense-of-the-forest.east': 'East',
    }
    # The shops (D207): a home shop whose reach covers the fountain where heroes return, as
    # Dota's, and a secret shop.
    files['buildings/home-shop.json'] = {'id': 'building.lanes.home-shop', 'base': 'building.neutral.merchant',
                                         'model': 'asset.models.props.neutral-snail-market',
                                         'icon': 'asset.portraits.buildings.neutral-snail-market',
                                         'shop': {'range': 26, 'stash': 6, 'wares': home_wares()}}
    files['buildings/secret-shop.json'] = {'id': 'building.lanes.secret-shop', 'base': 'building.neutral.merchant',
                                           'model': 'asset.models.props.neutral-hidden-hollow',
                                           'icon': 'asset.portraits.buildings.neutral-hidden-hollow',
                                           'shop': {'range': 6, 'wares': shop.wares(secret=True)}}
    text.update({'building.lanes.home-shop.name': 'Home Market',
                 'building.lanes.home-shop.description': 'Supplies and gear for heroes.',
                 'building.lanes.secret-shop.name': 'Hidden Hollow',
                 'building.lanes.secret-shop.description': 'Rare goods.'})
    couriers(files, text)
    # The shop (D207): Dota's items under the forest's names, their abilities and attributes.
    shop.files(files, text)
    awaken_heroes(files, text)
    attribute_bonus(files, text)
    files['text/en/map.json'] = dict(sorted(text.items()))
    for path, value in files.items():
        full = os.path.join(PACKAGE, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, 'w') as f:
            f.write(value if isinstance(value, str) else json.dumps(value, indent=2, ensure_ascii=False) + '\n')


# ---------------------------------------------------------------------------------------
# Terrain


def river_x(z):
    """The river's middle at `z` along BROOK."""
    pts = BROOK
    if z <= pts[0][1]:
        return pts[0][0]
    for (ax, az), (bx, bz) in zip(pts, pts[1:]):
        if az <= z <= bz:
            return ax + (bx - ax) * (z - az) / (bz - az)
    return pts[-1][0]


def in_valley(x, z):
    """The river valley (level 1): the pit, its neck, the channel and the lake's basin."""
    if math.hypot(x - PIT[0], z - PIT[1]) < 15:
        return True
    if abs(x - PIT[0]) < 8 and PIT[1] < z < 152:
        return True
    if 150 <= z <= 330 and abs(x - river_x(z)) < 20:
        return True
    cx, cz, rx, rz = LAKE_BASIN
    return ((x - cx) / rx) ** 2 + ((z - cz) / rz) ** 2 < 1


def valley_ring():
    """The valley's edge as a curve: round the pit, down the neck and the west bank, round the
    lake's basin, up the east bank."""
    px, pz = PIT
    a0 = math.degrees(math.acos(8 / 15))
    ring = []
    for k in range(0, 15):   # the pit, from its east neck round the north to its west neck
        t = math.radians(a0 - k * (180 + 2 * a0) / 14)
        ring.append([px + 15 * math.cos(t), pz + 15 * math.sin(t)])
    ring.append([px - 8, 150])
    cx, cz, rx, rz = LAKE_BASIN
    for z in range(152, 316, 12):
        ring.append([river_x(z) - 20, z])
    for k in range(0, 15):   # the basin, from the west bank round the south to the east bank
        t = math.radians(246.4 - k * (246.4 - (-66.4)) / 14)
        ring.append([cx + rx * math.cos(t), cz - rz * math.sin(t) * -1])
    for z in range(304, 151, -12):
        ring.append([river_x(z) + 20, z])
    ring.append([px + 8, 150])
    return [[round(x, 1), round(z, 1)] for x, z in ring]


def mask_rings(inside, step=2, tolerance=1.0):
    """The boundaries of the cells `inside(x, z)` holds, as simplified closed rings (world m)."""
    w = h = SIZE // step
    mask = [inside((i + 0.5) * step, (j + 0.5) * step) for j in range(h) for i in range(w)]
    edges = {}
    def m(i, j):
        return 0 <= i < w and 0 <= j < h and mask[j * w + i]
    for j in range(h):
        for i in range(w):
            if not m(i, j):
                continue
            if not m(i, j - 1): edges[(i, j)] = (i + 1, j)
            if not m(i + 1, j): edges[(i + 1, j)] = (i + 1, j + 1)
            if not m(i, j + 1): edges[(i + 1, j + 1)] = (i, j + 1)
            if not m(i - 1, j): edges[(i, j + 1)] = (i, j)
    rings = []
    while edges:
        start, cur = edges.popitem()
        ring = [start]
        while cur != start and cur in edges:
            ring.append(cur)
            cur = edges.pop(cur)
        if len(ring) >= 8:
            rings.append([[p[0] * step, p[1] * step] for p in ring])
    def rdp(pts):
        if len(pts) < 3:
            return pts
        (ax, az), (bx, bz) = pts[0], pts[-1]
        dx, dz = bx - ax, bz - az
        n = math.hypot(dx, dz) or 1e-9
        far, at = -1, 0
        for k in range(1, len(pts) - 1):
            d = abs((pts[k][0] - ax) * dz - (pts[k][1] - az) * dx) / n
            if d > far:
                far, at = d, k
        if far <= tolerance:
            return [pts[0], pts[-1]]
        return rdp(pts[:at + 1])[:-1] + rdp(pts[at:])
    out = []
    for r in rings:
        half = len(r) // 2
        out.append(rdp(r[:half + 1])[:-1] + rdp(r[half:] + [r[0]])[:-1])
    return out


def interior():
    """The ground the lanes enclose, as one loop along their middles."""
    north = NORTH + [mx(p) for p in reversed(NORTH)]
    south = SOUTH + [mx(p) for p in reversed(SOUTH)]
    return north + list(reversed(south))


BASE_RAMPS = [[96, 164], [128, 224], [96, 284]]
LAKE_RAMPS = [[200, 362]]


def terrain(c):
    def call(tool, **kw):
        return c.call(tool, map=M, **kw)

    whole = {'from': [-15.9, -15.9], 'to': [SIZE + 15.9, SIZE + 15.9]}
    call('map_blocks', op='flat')
    call('map_blocks', op='level', level=2, **whole)
    call('map_blocks', op='paint', kind='wall', **whole)
    # Everything the lanes enclose is open ground (the dressing's trees close the jungle),
    # and the lanes themselves.
    call('map_blocks', op='paint', points=interior(), fill=True, kind='ground')
    for line in (NORTH, MIDDLE, SOUTH):
        for q in (line, [mx(p) for p in line]):
            call('map_blocks', op='paint', points=q, radius=10, kind='ground')
    # The river valley, its ramps down from the mid lane, the jungles and the lake shore.
    ring = valley_ring()
    valley = call('map_outlines', op='create', points=ring, level=1, kind='ground')['id']
    ramps = sorted({tuple(q) for p in RIVER_RAMPS for q in (p, mx(p), mz(p), mx(mz(p)))}
                   | {tuple(q) for p in LAKE_RAMPS for q in (p, mx(p))})
    for q in ramps:
        for nudge in (0, 4, -4, 8, -8):
            at = [q[0], q[1] + nudge] if abs(q[1] - 224) > 1 or nudge == 0 else None
            if at is None:
                continue
            try:
                call('map_outlines', op='add_ramp', id=valley, at=at, direction='in', width=14, length=10,
                     edges='straight')
                break
            except RuntimeError as error:
                print('valley ramp', at, error)
        else:
            raise RuntimeError(f'no valley ramp fits near {q}')
    # The river: shallow water over the whole valley floor but the ramps (each runs down to
    # its edge), the Queen's pool and the lake wadable but for the lake's deep middle.
    laid = next(o for o in call('map_outlines', op='list')['outlines'] if o['id'] == valley)['ramps']
    def dry(x, z):
        for r in laid:
            (ax, az), (fx, fz) = r['at'], r['falls']
            along = (x - ax) * fx + (z - az) * fz
            across = abs(-(x - ax) * fz + (z - az) * fx)
            if -2 <= along <= 11 and across <= 8.5:
                return True
        return False
    water = max(mask_rings(lambda x, z: in_valley(x, z) and not dry(x, z), step=1, tolerance=0.6), key=len)
    call('map_outlines', op='create', points=water, level=1, kind='water', surface=SURFACE, depth=0.4)
    # The bases on their plateaus, three ramps each.
    for q, at in ((BASE, BASE_RAMPS), ([mx(p) for p in BASE], [mx(p) for p in BASE_RAMPS])):
        oid = call('map_outlines', op='create', points=q, level=3, kind='ground')['id']
        for p in at:
            call('map_outlines', op='add_ramp', id=oid, at=p, width=16, length=12, edges='straight')
    # The large camps' knolls, one ramp each.
    for k in (KNOLL, mx(KNOLL), mz(KNOLL), mx(mz(KNOLL))):
        ramp = [k[0] + (KNOLL_RAMP[0] - KNOLL[0]) * (1 if k[0] < C else -1), k[1]]
        oid = call('map_outlines', op='create', points=blob(k[0], k[1], 13, 12, n=18, wobble=0.08, seed=11),
                   level=3, kind='ground')['id']
        call('map_outlines', op='add_ramp', id=oid, at=ramp, width=10, length=12, edges='straight')
    call('map_outlines', op='create', points=LAKE_DEEP, level=1, kind='water', surface=SURFACE, depth=1.8)


# ---------------------------------------------------------------------------------------
# Starts, players, buildings, camps, regions, the script


def placement(pid, definition, at, owner, **extra):
    p = {'id': pid, 'definition': definition, 'position': {'x': at[0], 'y': at[1]},
         'rotation': 0.0, 'owner': owner}
    p.update(extra)
    return p


def entities():
    complete = {'initialState': {'construction': 'complete'}}
    out = []
    for side, colony, heart, tower, mirror in (('west', 'player.17', 'building.lanes.west-heart', 'building.lanes.west-tower', lambda p: p),
                                               ('east', 'player.18', 'building.lanes.east-heart', 'building.lanes.east-tower', bx)):
        out.append(placement(f'{side}.heart', heart, mirror(HEART), colony, vital=True, **complete))
        for (lane, role), at in BARRACKS.items():
            out.append(placement(f'{side}.barracks.{lane}.{role}', f'building.lanes.{side}-{role}-barracks',
                                 mirror(at), colony, **complete))
        for i, t in enumerate(TOWERS):
            # By the Heart tier 4, the gates 3, inner 2, outer 1.
            tier = 4 if i < 2 else 3 if i < 5 else 2 if i < 8 else 1
            out.append(placement(f'{side}.tower.{i + 1}', tower + (f'-t{tier}' if tier > 1 else ''),
                                 mirror(t), colony, **complete))
        out.append(placement(f'{side}.fountain', 'building.lanes.fountain', mirror(FOUNTAIN), 'none', **complete))
        out.append(placement(f'{side}.shop', 'building.lanes.home-shop', mirror(SHOP), 'none',
                             initialState={'construction': 'complete', 'wares': home_wares()}))
        secret = SECRET_SHOPS[side]
        out.append(placement(f'{side}.secret-shop', 'building.lanes.secret-shop', secret, 'none',
                             initialState={'construction': 'complete', 'wares': shop.wares(secret=True)}))
    return out


def home_wares():
    """A home shop's wares: every tab of the shop but the hidden one (D207)."""
    return shop.wares(secret=False)


def shop_wares():
    """Writes every shop's wares into the map's placements (map.json; the rest of the map
    needs the editor to rebuild)."""
    path = os.path.join(PACKAGE, 'map.json')
    m = json.load(open(path))
    for e in m['entities']:
        if e['id'] in ('west.shop', 'east.shop'):
            e['definition'] = 'building.lanes.home-shop'
            e['initialState']['wares'] = home_wares()
        if e['id'] in ('west.secret-shop', 'east.secret-shop'):
            e['definition'] = 'building.lanes.secret-shop'
            e['initialState']['wares'] = shop.wares(secret=True)
    with open(path, 'w') as f:
        f.write(json.dumps(m, indent=2, ensure_ascii=False) + '\n')


def camps_and_members():
    camps, members = [], []
    homes = []
    for name, home, units, tier in CAMPS:
        for tag, h in (('nw', home), ('sw', mz(home)), ('ne', mx(home)), ('se', mx(mz(home)))):
            homes.append((f'camp.{tag}-{name}', h, units, tier))
    homes.append(('camp.river-queen', BOSS[1], BOSS[2], BOSS[3]))
    for cid, h, units, tier in homes:
        ids = []
        for k, (definition, dx, dz) in enumerate(units):
            pid = f'{cid}/{k + 1}'
            ids.append(pid)
            members.append(placement(pid, definition, [h[0] + dx, h[1] + dz], 'none'))
        camps.append({'id': cid, 'members': ids, 'home': {'x': h[0], 'y': h[1]},
                      'aggroRange': 6, 'leash': 12, 'aggression': 'players',
                      'lootPool': {'easy': 'loot.camp.easy', 'medium': 'loot.camp.medium', 'hard': 'loot.camp.hard'}[tier]})
    return camps, members, homes


def regions(homes):
    out = [{'id': k, 'x': int(v[0][0]), 'y': int(v[0][1]), 'radius': v[1]} for k, v in REGIONS.items()]
    for cid, h, _, _ in homes:
        out.append({'id': cid, 'x': int(h[0]), 'y': int(h[1]), 'radius': 9})
    return sorted(out, key=lambda r: r['id'])


def starts():
    out = []
    # Odd seats West, even East: the first six seats of any lobby are three a side.
    for i, s in enumerate(SEATS):
        out.append({'player': 2 * i + 1, 'x': s[0], 'z': s[1], 'team': 1})
        out.append({'player': 2 * i + 2, 'x': mx(s)[0], 'z': s[1], 'team': 2})
    return out


def script(homes):
    camp_lines = []
    for cid, h, units, _ in homes:
        members = ', '.join('{"%s", %d, %d}' % (d, h[0] + dx, h[1] + dz) for d, dx, dz in units)
        respawn = 300 if cid == 'camp.river-queen' else 60
        camp_lines.append('  {id = "%s", every = %d, units = {%s}},' % (cid, respawn, members))
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'defense_of_the_forest.lua')) as f:
        source = f.read()
    return source.replace('--CAMPS--', '\n'.join(camp_lines))


def build(c):
    # Recorded art and sound (the announcer's voice) and the map's interface outlive a
    # rebuild.
    keep = os.path.join(os.path.dirname(PACKAGE), '.' + M + '-keep')
    if os.path.isdir(PACKAGE):
        for sub in ('assets', 'sounds', 'ui'):
            if os.path.isdir(os.path.join(PACKAGE, sub)):
                shutil.move(os.path.join(PACKAGE, sub), os.path.join(keep, sub))
        shutil.rmtree(PACKAGE)
    c.call('create_map', id=M, name=NAME, size=SIZE, folder='skirmish')
    for sub in ('assets', 'sounds', 'ui'):
        if os.path.isdir(os.path.join(keep, sub)):
            shutil.move(os.path.join(keep, sub), os.path.join(PACKAGE, sub))
    if os.path.isdir(keep):
        shutil.rmtree(keep)
    c.call('problems')
    c.call('save', force=True)
    content()
    terrain(c)
    camps, members, homes = camps_and_members()
    value = c.call('read_document', document=D)['value']
    value['bases'] = []
    value['playable'] = {'x': 32, 'z': 32, 'width': SIZE - 64, 'height': SIZE - 64}
    value['landscape'] = {'environment': {'hour': 15.5, 'playing': False,
                                          'atmosphere': 'atmosphere.enchanted-forest-night',
                                          'weather': {'kind': 'enchantedForest'}}}
    value['playerStarts'] = starts()
    value['entities'] = entities() + members
    value['camps'] = camps
    value['mission'] = {
        'victory': 'skirmish',
        'regions': regions(homes),
        'players': [
            {'player': 17, 'race': 'ants', 'team': 1, 'color': 'teal', 'ai': {'behaviour': 'passive'}},
            {'player': 18, 'race': 'beetles', 'team': 2, 'color': 'orange', 'ai': {'behaviour': 'passive'}},
        ],
        'options': [{'id': 'heroes', 'name': 'option.defense-of-the-forest.heroes', 'choices': [
            {'id': 'choose', 'name': 'option.defense-of-the-forest.heroes.choose'},
            {'id': 'random', 'name': 'option.defense-of-the-forest.heroes.random'}]},
            {'id': 'mode', 'name': 'option.defense-of-the-forest.mode', 'choices': [
                {'id': 'turbo', 'name': 'option.defense-of-the-forest.mode.turbo'},
                {'id': 'normal', 'name': 'option.defense-of-the-forest.mode.normal'}]}],
        # Strength, agility and intelligence (D206): the script keeps them.
        'stats': [{'id': k, 'name': f'stat.defense-of-the-forest.{k}',
                   'icon': f'asset.icons.defense-of-the-forest.stat-{k}',
                   'description': f'stat.defense-of-the-forest.{k}.description'}
                  for k in ('strength', 'agility', 'intelligence')],
    }
    lua = f'maps/skirmish/{M}.utcm/mission.lua'
    c.call('edit', label='Defense of the Forest: starts, players, buildings, camps, script',
           commands=[{'op': 'set', 'document': D, 'pointer': '', 'value': value},
                     {'op': 'create', 'document': lua, 'value': script(homes)}])
    c.call('edit', label='Defense of the Forest: description', commands=[
        {'op': 'set', 'document': f'maps/skirmish/{M}.utcm/package.json', 'pointer': '/description',
         'value': 'Three lanes, two Hearts. Pick a hero, push with the waves, break the enemy Heart.'}])
    print(json.dumps(c.call('problems'), indent=1)[:3000])
    c.call('save', force=True)


if __name__ == '__main__':
    build(mcp.Client())
