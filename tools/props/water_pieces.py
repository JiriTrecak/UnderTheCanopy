"""Water pieces (D163): lily pads and floating leaves lying on the water's surface.

Each piece is an asset folder with `geometry.glb`, a one-metre card embedding its image
(straight colour, coverage in alpha, colour bled past the edge so mips never darken it):
the editor picks and previews the card, the water draws its cooked image
(`<asset>/geometry.glb#material0.base`) on the surface; a
`scenery/water/<name>.json` of `type` `water`, and the request it was painted from
(`generation.json`). Runs on Blender's bundled Python, which has numpy and OpenImageIO:

    PY="$(ls /Applications/Blender.app/Contents/Resources/*/python/bin/python3* | head -1)"
    "$PY" tools/props/water_pieces.py tools/props/water_pieces.json

The manifest: `{"pieces": [{name, title, src, request?}]}`, `src` a picked gpt-image
painting (1024², transparent background) and `request` the record `concept.sh` wrote
beside it, both inside the old repository (`tools/buildings/concept.sh` paints them).
"""
import json, os, struct, subprocess, sys
import numpy as np
import OpenImageIO as oiio

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SIZE = 512
ASSETS = 'base/assets/environment/water'
SCENERY = 'base/scenery/water'


def old_repository():
    """The old repository sits beside the main checkout (also from a worktree)."""
    common = subprocess.check_output(['git', '-C', ROOT, 'rev-parse', '--path-format=absolute',
                                      '--git-common-dir'], text=True).strip()
    return os.path.join(os.path.dirname(common), '..', 'Settlers 3 Web')


def load(path):
    buf = oiio.ImageBuf(path)
    spec = buf.spec()
    px = buf.get_pixels(oiio.FLOAT).reshape(spec.height, spec.width, spec.nchannels)
    if spec.nchannels == 3:
        px = np.concatenate([px, np.ones(px.shape[:2] + (1,), np.float32)], axis=2)
    return px[:, :, :4]


def resized(px, size):
    spec = oiio.ImageSpec(px.shape[1], px.shape[0], 4, oiio.FLOAT)
    buf = oiio.ImageBuf(spec)
    buf.set_pixels(oiio.ROI(), px)
    out = oiio.ImageBufAlgo.resize(buf, roi=oiio.ROI(0, size, 0, size, 0, 1, 0, 4))
    return out.get_pixels(oiio.FLOAT).reshape(size, size, 4)


def bled(px, rounds=24):
    """Straight colour, carried out past the coverage edge by averaging the covered
    neighbours, then the piece's mean colour everywhere left."""
    a = px[:, :, 3]
    # Resizing premultiplied nothing: un-blend the edge's colour from the black it met.
    rgb = np.where(a[..., None] > 1e-3, px[:, :, :3] / np.maximum(a[..., None], 1e-3), 0.0)
    rgb = np.clip(rgb, 0.0, 1.0)
    known = a > 0.5
    rgb = rgb * known[..., None]
    for _ in range(rounds):
        total = np.zeros_like(rgb)
        count = np.zeros(known.shape, np.float32)
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dx == 0 and dy == 0:
                    continue
                total += np.roll(np.roll(rgb * known[..., None], dy, 0), dx, 1)
                count += np.roll(np.roll(known.astype(np.float32), dy, 0), dx, 1)
        grow = (~known) & (count > 0)
        rgb[grow] = total[grow] / count[grow][:, None]
        known = known | grow
    mean = rgb[a > 0.5].mean(axis=0) if (a > 0.5).any() else np.array([0.3, 0.4, 0.2])
    rgb[~known] = mean
    return np.concatenate([rgb, a[..., None]], axis=2)


def write_png(px, path):
    spec = oiio.ImageSpec(px.shape[1], px.shape[0], 4, oiio.UINT8)
    out = oiio.ImageOutput.create(path)
    out.open(path, spec)
    out.write_image((np.clip(px, 0, 1) * 255 + 0.5).astype(np.uint8))
    out.close()


def card_glb(png, name):
    """A one-metre square card at the origin, facing up, textured with `png` (bytes),
    cut out by its alpha and seen from both sides."""
    h = 0.5
    positions = np.array([[-h, 0, -h], [h, 0, -h], [-h, 0, h], [h, 0, h]], np.float32)
    normals = np.array([[0, 1, 0]] * 4, np.float32)
    uvs = np.array([[0, 0], [1, 0], [0, 1], [1, 1]], np.float32)
    indices = np.array([0, 2, 1, 1, 2, 3], np.uint16)
    chunks = [positions.tobytes(), normals.tobytes(), uvs.tobytes(), indices.tobytes(), png]
    views, offset, blob = [], 0, b''
    for i, data in enumerate(chunks):
        pad = (-len(blob)) % 4
        blob += b'\0' * pad
        offset = len(blob)
        view = {'buffer': 0, 'byteOffset': offset, 'byteLength': len(data)}
        if i < 3:
            view['target'] = 34962
        elif i == 3:
            view['target'] = 34963
        views.append(view)
        blob += data
    blob += b'\0' * ((-len(blob)) % 4)
    gltf = {
        'asset': {'version': '2.0', 'generator': 'tools/props/water_pieces.py'},
        'scene': 0,
        'scenes': [{'nodes': [0]}],
        'nodes': [{'mesh': 0, 'name': name}],
        'meshes': [{'name': name, 'primitives': [{
            'attributes': {'POSITION': 0, 'NORMAL': 1, 'TEXCOORD_0': 2},
            'indices': 3, 'material': 0}]}],
        'materials': [{'name': name, 'doubleSided': True, 'alphaMode': 'MASK', 'alphaCutoff': 0.5,
                       'pbrMetallicRoughness': {'baseColorTexture': {'index': 0},
                                                'metallicFactor': 0.0, 'roughnessFactor': 0.6}}],
        'textures': [{'source': 0, 'sampler': 0}],
        'samplers': [{'magFilter': 9729, 'minFilter': 9987, 'wrapS': 33071, 'wrapT': 33071}],
        'images': [{'bufferView': 4, 'mimeType': 'image/png'}],
        'accessors': [
            {'bufferView': 0, 'componentType': 5126, 'count': 4, 'type': 'VEC3',
             'min': [-h, 0, -h], 'max': [h, 0, h]},
            {'bufferView': 1, 'componentType': 5126, 'count': 4, 'type': 'VEC3'},
            {'bufferView': 2, 'componentType': 5126, 'count': 4, 'type': 'VEC2'},
            {'bufferView': 3, 'componentType': 5123, 'count': 6, 'type': 'SCALAR'},
        ],
        'bufferViews': views,
        'buffers': [{'byteLength': len(blob)}],
    }
    text = json.dumps(gltf, separators=(',', ':')).encode()
    text += b' ' * ((-len(text)) % 4)
    body = struct.pack('<I4s', len(text), b'JSON') + text + struct.pack('<I4s', len(blob), b'BIN\0') + blob
    return struct.pack('<4sII', b'glTF', 2, 12 + len(body)) + body


def write_json(value, path):
    with open(path, 'w') as f:
        json.dump(value, f, indent=2)
        f.write('\n')


def build(piece):
    name = piece['name']
    folder = os.path.join(ROOT, ASSETS, name)
    os.makedirs(folder, exist_ok=True)
    old = old_repository()
    px = bled(resized(load(os.path.join(old, piece['src'])), SIZE))
    albedo = os.path.join(folder, '.albedo.png')
    write_png(px, albedo)
    with open(albedo, 'rb') as f:
        png = f.read()
    os.remove(albedo)
    with open(os.path.join(folder, 'geometry.glb'), 'wb') as f:
        f.write(card_glb(png, name))
    resources = [{'role': 'geometry', 'index': 1, 'format': 'glb'}]
    if piece.get('request'):
        request = json.load(open(os.path.join(old, piece['request'])))
        request.pop('requestId', None)
        request.pop('usage', None)
        write_json(request, os.path.join(folder, 'generation.json'))
        resources.append({'role': 'generation', 'index': 1, 'format': 'json'})
    asset_id = 'asset.models.environment.water-' + name
    write_json({
        'id': asset_id,
        'name': piece['title'],
        'kind': 'foliage',
        'tags': ['water', 'water-piece'],
        'resources': resources,
        'transform': {'scale': 1, 'pivot': [0, 0, 0], 'up': 'Y', 'forward': '+Z'},
        'capabilities': {'groundContact': {'mode': 'water'}},
        'license': 'Painted with gpt-image-2.5 for Under the Canopy (tools/props/water_pieces.py).',
    }, os.path.join(folder, 'asset.json'))
    os.makedirs(os.path.join(ROOT, SCENERY), exist_ok=True)
    write_json({
        'id': 'scenery.water-' + name,
        'name': piece['title'],
        'category': 'water',
        'type': 'water',
        'model': asset_id,
    }, os.path.join(ROOT, SCENERY, name + '.json'))
    print(name, asset_id)


if __name__ == '__main__':
    manifest = json.load(open(sys.argv[1]))
    for piece in manifest['pieces']:
        build(piece)
