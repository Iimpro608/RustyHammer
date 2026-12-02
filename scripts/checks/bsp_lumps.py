"""Element counts of the BSP lumps that have engine or tool limits (Source BSP v19-21)."""
import struct

# lump index, element size
SIZES = {
    'planes': (1, 20), 'vertexes': (3, 12), 'nodes': (5, 32), 'texinfo': (6, 72), 'faces': (7, 56), 'leaves': (10, 32),
    'edges': (12, 4), 'surfedges': (13, 4), 'models': (14, 48), 'leaffaces': (16, 2), 'leafbrushes': (17, 2),
    'brushes': (18, 12), 'brushsides': (19, 8), 'origfaces': (27, 56), 'primitives': (37, 10), 'primverts': (38, 12),
    'primindices': (39, 2),
}
LIMITS = {
    'planes': 65536, 'vertexes': 65536, 'nodes': 65536, 'texinfo': 32768, 'faces': 65536, 'leaves': 65536, 'edges': 256000,
    # brushsides: where the shipped vbsp++ stops (MAX_MAP_BRUSHSIDES), well under the engine's 655350
    'surfedges': 512000, 'leaffaces': 65536, 'leafbrushes': 65536, 'brushes': 65536, 'brushsides': 131072, 'origfaces': 65536,
    'primitives': 32768, 'primverts': 65536, 'primindices': 65536,
}


def lumps(path):
    with open(path, 'rb') as f:
        head = f.read(8 + 64 * 16)
    ident, ver = struct.unpack('<4si', head[:8])
    assert ident == b'VBSP', ident
    out = {'version': ver}
    for name, (i, size) in SIZES.items():
        ofs, ln, lv, cc = struct.unpack('<iiii', head[8 + i * 16: 24 + i * 16])
        # leaves of BSP v19 carry the ambient lighting and are 56 bytes
        if name == 'leaves' and ver <= 19 and lv == 0:
            size = 56
        out[name] = ln // size
    return out


if __name__ == '__main__':
    import sys, json
    print(json.dumps(lumps(sys.argv[1]), indent=1))
