"""Writes a biome with the biomes it is `base`d on merged under it (objects field by field,
anything else replaces, null removes, as `canopy_render::look::merge`), so it stands alone
and its bases can be deleted.

    python3 tools/maps/flatten_biome.py <biome id>"""
import copy, json, os, sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
FOLDER = os.path.join(ROOT, 'base', 'landscape', 'biomes')


def merge(base, top):
    if isinstance(base, dict) and isinstance(top, dict):
        for k, v in top.items():
            if v is None:
                base.pop(k, None)
            elif k in base:
                base[k] = merge(base[k], v)
            else:
                base[k] = v
        return base
    return top


def main():
    biome = sys.argv[1]
    path = os.path.join(FOLDER, biome + '.json')
    own = json.load(open(path))
    chain, b = [], biome
    while b:
        d = json.load(open(os.path.join(FOLDER, b + '.json')))
        chain.append(d)
        b = d.pop('base', None)
    doc = {}
    for d in reversed(chain):
        doc = merge(doc, copy.deepcopy(d))
    own.pop('base', None)
    out = {k: doc[k] for k in own}
    out.update({k: v for k, v in doc.items() if k not in out})
    with open(path, 'w') as f:
        json.dump(out, f, indent=2, ensure_ascii=False)
        f.write('\n')
    print('flattened', biome, 'from', len(chain), 'files')


if __name__ == '__main__':
    main()
