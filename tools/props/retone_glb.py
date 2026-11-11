"""Regrades a model's base colour texture inside its `.glb`, in place: darker or lighter
(`--tone`), less or more saturated (`--saturation`), and tinted (`--tint r g b`), as
`import_tripo.py`'s "tone", "saturation" and "tint" do at import, for a piece already in the
repository whose raw export is gone. The other textures and the mesh stay byte for byte.

Runs on Blender's bundled Python (numpy, OpenImageIO):

    "$(ls /Applications/Blender.app/Contents/Resources/*/python/bin/python3* | head -1)" \\
        tools/props/retone_glb.py <geometry.glb> [--tone 1] [--saturation 1] [--tint 1 1 1]"""
import argparse, json, os, struct, tempfile
import numpy as np
import OpenImageIO as oiio


def read_glb(path):
    data = open(path, 'rb').read()
    assert data[:4] == b'glTF', path
    n = struct.unpack('<I', data[12:16])[0]
    doc = json.loads(data[20:20 + n])
    rest = data[20 + n:]
    blen = struct.unpack('<I', rest[:4])[0]
    assert rest[4:8] == b'BIN\0'
    return doc, bytearray(rest[8:8 + blen])


def write_glb(path, doc, binary):
    text = json.dumps(doc, separators=(',', ':')).encode()
    text += b' ' * (-len(text) % 4)
    binary = bytes(binary) + b'\0' * (-len(binary) % 4)
    total = 12 + 8 + len(text) + 8 + len(binary)
    out = b'glTF' + struct.pack('<II', 2, total)
    out += struct.pack('<I', len(text)) + b'JSON' + text
    out += struct.pack('<I', len(binary)) + b'BIN\0' + binary
    open(path, 'wb').write(out)


def main():
    p = argparse.ArgumentParser()
    p.add_argument('glb')
    p.add_argument('--tone', type=float, default=1.0)
    p.add_argument('--saturation', type=float, default=1.0)
    p.add_argument('--tint', type=float, nargs=3, default=[1.0, 1.0, 1.0])
    a = p.parse_args()
    doc, binary = read_glb(a.glb)
    images = set()
    for m in doc.get('materials', []):
        t = m.get('pbrMetallicRoughness', {}).get('baseColorTexture')
        if t is not None:
            images.add(doc['textures'][t['index']]['source'])
    views = doc['bufferViews']
    # Rebuild the binary chunk view by view, the base colour images regraded.
    chunks = []
    for k, v in enumerate(views):
        start = v.get('byteOffset', 0)
        chunks.append(bytes(binary[start:start + v['byteLength']]))
    for i in images:
        img = doc['images'][i]
        view = img['bufferView']
        mime = img.get('mimeType', 'image/png')
        ext = '.png' if 'png' in mime else '.jpg'
        with tempfile.TemporaryDirectory() as tmp:
            src = os.path.join(tmp, 'in' + ext)
            open(src, 'wb').write(chunks[view])
            buf = oiio.ImageBuf(src)
            spec = buf.spec()
            px = buf.get_pixels(oiio.FLOAT)
            rgb = px[:, :, :3]
            grey = (rgb @ np.array([0.2126, 0.7152, 0.0722], np.float32))[:, :, None]
            px[:, :, :3] = np.clip((grey + (rgb - grey) * a.saturation) * a.tone * np.array(a.tint, np.float32), 0, 1)
            out = oiio.ImageBuf(oiio.ImageSpec(spec.width, spec.height, spec.nchannels, oiio.UINT8))
            out.set_pixels(oiio.ROI(0, spec.width, 0, spec.height, 0, 1, 0, spec.nchannels), px)
            dst = os.path.join(tmp, 'out' + ext)
            if ext == '.jpg':
                out.specmod().attribute('compression', 'jpeg:92')
            out.write(dst)
            chunks[view] = open(dst, 'rb').read()
    binary = bytearray()
    for v, c in zip(views, chunks):
        binary += b'\0' * (-len(binary) % 4)
        v['byteOffset'] = len(binary)
        v['byteLength'] = len(c)
        binary += c
    doc['buffers'][0]['byteLength'] = len(binary)
    write_glb(a.glb, doc, binary)
    print('regraded', len(images), 'image(s) in', a.glb)


if __name__ == '__main__':
    main()
