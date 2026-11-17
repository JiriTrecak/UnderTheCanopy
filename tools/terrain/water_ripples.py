"""The water's ripple normal map (D184): a seamless 512² tile of small wind ripples for the
water's Single Layer Water shading, which reads its red and green as the surface's slopes.

Built from a few hundred sine ripples whose wave numbers are whole, so the tile repeats
without a seam: most run with the wind, a few across it, their heights falling with their
frequency like a calm water's spectrum. Slopes are stored around 0.5 (red: x, green: y) with
blue rebuilt, as a tangent-space normal map.

    python3 tools/terrain/water_ripples.py            # writes base/assets/textures/water-ripples/
"""
import json, math, os, struct, zlib
import numpy as np

SIZE = 512
OUT = os.path.join(os.path.dirname(__file__), '..', '..', 'base', 'assets', 'textures', 'water-ripples')
SEED = 7


def ripples(size=SIZE, seed=SEED):
    rng = np.random.default_rng(seed)
    y, x = np.mgrid[0:size, 0:size].astype(np.float64) / size
    dx = np.zeros((size, size)); dy = np.zeros((size, size))
    wind = math.radians(25.0)
    for _ in range(360):
        k = rng.uniform(3.0, 40.0)                       # cycles across the tile
        a = wind + rng.normal(0.0, 0.55)                 # mostly with the wind
        kx, ky = round(k * math.cos(a)), round(k * math.sin(a))
        if kx == 0 and ky == 0:
            continue
        kk = math.hypot(kx, ky)
        amp = kk ** -1.6 * rng.uniform(0.6, 1.4)
        phase = rng.uniform(0.0, 2.0 * math.pi)
        c = np.cos(2.0 * math.pi * (kx * x + ky * y) + phase) * amp * 2.0 * math.pi
        dx += c * kx; dy += c * ky
    scale = 0.18 / max(np.std(dx), np.std(dy))           # slopes about ±0.18 around level
    dx *= scale; dy *= scale
    n = np.stack([-dx, -dy, np.ones_like(dx)], -1)
    n /= np.linalg.norm(n, axis=-1, keepdims=True)
    return n


def png(path, rgb):
    h, w, _ = rgb.shape
    raw = b''.join(b'\x00' + rgb[r].tobytes() for r in range(h))
    chunk = lambda t, d: struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)
    with open(path, 'wb') as f:
        f.write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0))
                + chunk(b'IDAT', zlib.compress(raw, 9)) + chunk(b'IEND', b''))


if __name__ == '__main__':
    n = ripples()
    rgb = np.clip(np.round((n * 0.5 + 0.5) * 255.0), 0, 255).astype(np.uint8)
    os.makedirs(OUT, exist_ok=True)
    png(os.path.join(OUT, 'normal.png'), rgb)
    json.dump({'id': 'asset.textures.water-ripples', 'name': 'Water ripples', 'kind': 'texture', 'tags': ['water'],
               'resources': [{'role': 'normal', 'index': 1, 'format': 'png'}],
               'license': 'Original artwork created for Under the Canopy.'},
              open(os.path.join(OUT, 'asset.json'), 'w'), indent=2)
    open(os.path.join(OUT, 'asset.json'), 'a').write('\n')
    print('wrote', os.path.normpath(OUT), 'slope range', round(float(n[..., 0].min()), 3), round(float(n[..., 0].max()), 3))
