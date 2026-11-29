"""Reads a compiled BSP back: displacements, sky faces, spawn and sun in the entities, lighting, leak in the vbsp log."""
import re, struct


def lump(data, i):
    ofs, ln, _v, _cc = struct.unpack_from('<iiii', data, 8 + i * 16)
    return data[ofs:ofs + ln]


def read(path):
    data = open(path, 'rb').read()
    assert data[:4] == b'VBSP', data[:4]
    ver = struct.unpack_from('<i', data, 4)[0]
    ents = lump(data, 0).decode('latin1', errors='replace')
    texinfo = lump(data, 6)
    flags = [struct.unpack_from('<i', texinfo, k * 72 + 64)[0] for k in range(len(texinfo) // 72)]
    faces = lump(data, 7)
    sky_faces = 0
    disp_faces = 0
    for k in range(len(faces) // 56):
        tex = struct.unpack_from('<h', faces, k * 56 + 10)[0]
        disp = struct.unpack_from('<h', faces, k * 56 + 12)[0]
        if 0 <= tex < len(flags) and flags[tex] & 0x4:
            sky_faces += 1
        if disp >= 0:
            disp_faces += 1
    classes = re.findall(r'"classname" "([^"]+)"', ents)
    sky = re.search(r'"skyname" "([^"]+)"', ents)
    return {
        'version': ver,
        'dispinfo': len(lump(data, 26)) // 176,
        'disp_faces': disp_faces,
        'sky_faces': sky_faces,
        'classes': classes,
        'skyname': sky.group(1) if sky else None,
        'lighting_ldr': len(lump(data, 8)),
        'lighting_hdr': len(lump(data, 53)),
        'worldlights': len(lump(data, 15)) // 88,
        'spawn_origin': spawn_origin(path),
    }


def spawn_origin(path):
    data = open(path, 'rb').read()
    ents = lump(data, 0).decode('latin1', errors='replace')
    for block in re.findall(r'\{[^{}]*\}', ents):
        if '"info_player_start"' in block:
            m = re.search(r'"origin" "([^"]+)"', block)
            return [float(x) for x in m.group(1).split()] if m else None
    return None


if __name__ == '__main__':
    import sys, json
    print(json.dumps(read(sys.argv[1]), indent=1)[:3000])
