"""Where a generic doodad's scenery file lives (`base/scenery/doodads/<family>/<name>.json`,
skill canopy-assets, Placeable scenery): its family read from its name, its file named by
its id (`scenery.doodads.log` → `log.json`, `scenery.mega.acorn` → `mega-acorn.json`), so the
scripts that write doodads agree on one layout."""
import os
import re

FAMILIES = [
    ('logs', r'bridge'),
    ('water', r'dew|drop|bead|lily|cattail|reed'),
    ('mushrooms', r'mushroom|inkcap|mycena|porcini|parasol|puffball|morel|toadstool|fungus|buttons'),
    ('rocks', r'rock|boulder|stone|pebble|rubble|spire|slab|wedge|ledge'),
    ('litter', r'leaf|litter|acorn|cup|nut|burr|cone|needle|seed|feather|shell|husk|nest|amber|withered'),
    ('logs', r'log|branch|twig|stick|bark|root'),
    ('trees', r'tree|pine|oak|sapling|stump|trunk'),
    ('plants', r'.'),
]


def path(root, scenery_id):
    name = scenery_id.removeprefix('scenery.').removeprefix('doodads.').replace('.', '-')
    family = next(f for f, pattern in FAMILIES if re.search(pattern, name))
    return os.path.join(root, 'base', 'scenery', 'doodads', family, name + '.json')
