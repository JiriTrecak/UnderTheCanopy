"""Reads and writes a map package's `.grid` files (crates/content/src/map/grid.rs): a
16-byte header (`UTCG`, format 1, element, codec 1 zlib, filter 1 byte-shuffled, width,
height) and the samples, byte-shuffled and zlib-compressed."""
import struct, zlib

ELEMENTS = {1: 4, 2: 1, 3: 4, 4: 2}  # f32, u8, rgba8, i16: bytes per sample


def read(path):
    """(element code, width, height, raw little-endian sample bytes)."""
    data = open(path, 'rb').read()
    assert data[:4] == b'UTCG', path
    element, codec, filt = data[5], data[6], data[7]
    width, height = struct.unpack('<II', data[8:16])
    body = zlib.decompress(data[16:]) if codec == 1 else data[16:]
    size = ELEMENTS[element]
    if filt & 1 and size > 1:
        n = width * height
        body = bytes(body[b * n + i] for i in range(n) for b in range(size))
    return element, width, height, body


def write(path, element, width, height, raw):
    size = ELEMENTS[element]
    n = width * height
    assert len(raw) == n * size
    body = bytes(raw[i * size + b] for b in range(size) for i in range(n)) if size > 1 else bytes(raw)
    header = b'UTCG' + bytes([1, element, 1, 1 if size > 1 else 0]) + struct.pack('<II', width, height)
    open(path, 'wb').write(header + zlib.compress(body, 9))
