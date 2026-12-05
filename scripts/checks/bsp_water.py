"""What a compiled map says about its water: brushes with CONTENTS_WATER and their top materials, leaves of water,
the fluid entries of the physics lump (what makes things float) and the water materials' texdata.
usage: bsp_water.py <map.bsp> [...]"""
import json, re, struct, sys

WATER, SOLID, SLIME = 0x20, 0x1, 0x10


def lumps(b):
    return [struct.unpack_from('<ii', b, 8 + k * 16) for k in range(64)]


def lump(b, L, k):
    o, n = L[k]
    return b[o:o + n]


def report(path):
    b = open(path, 'rb').read()
    ver = struct.unpack_from('<i', b, 4)[0]
    L = lumps(b)
    sdata, stab = lump(b, L, 43), lump(b, L, 44)
    names = []
    for k in range(len(stab) // 4):
        o = struct.unpack_from('<i', stab, k * 4)[0]
        names.append(sdata[o:sdata.index(b'\0', o)].decode('latin1'))
    tdata = lump(b, L, 2)
    td_name = [names[struct.unpack_from('<i', tdata, k * 32 + 12)[0]] for k in range(len(tdata) // 32)]
    tinfo = lump(b, L, 6)
    ti_td = [struct.unpack_from('<i', tinfo, k * 72 + 68)[0] for k in range(len(tinfo) // 72)]
    sides = lump(b, L, 19)
    brushes = lump(b, L, 18)
    out = {'map': path, 'version': ver, 'water_brushes': [], 'leaves': {}, 'fluids': []}
    for k in range(len(brushes) // 12):
        first, num, contents = struct.unpack_from('<iii', brushes, k * 12)
        mats = set()
        for s in range(first, first + num):
            _, ti, _, bevel = struct.unpack_from('<Hhhh', sides, s * 8)
            if ti >= 0 and not bevel:
                mats.add(td_name[ti_td[ti]].lower())
        if contents & (WATER | SLIME) or any('water' in m for m in mats):
            out['water_brushes'].append({'brush': k, 'contents': hex(contents), 'materials': sorted(mats)})
    leaves = lump(b, L, 10)
    size = 32 if ver >= 20 else 56
    for k in range(len(leaves) // size):
        c = struct.unpack_from('<i', leaves, k * size)[0]
        if c & (WATER | SLIME):
            out['leaves'][hex(c)] = out['leaves'].get(hex(c), 0) + 1
    phys = lump(b, L, 29)
    at = 0
    while at + 16 <= len(phys):
        mi, dsize, ksize, nsolid = struct.unpack_from('<iiii', phys, at)
        if mi == -1:
            break
        text = phys[at + 16 + dsize:at + 16 + dsize + ksize].decode('latin1', 'replace')
        for f in re.findall(r'fluid\s*\{([^}]*)\}', text):
            kv = dict(re.findall(r'"([^"]+)"\s*"([^"]*)"', f))
            out['fluids'].append({'model': mi, **kv})
        at += 16 + dsize + ksize
    ents = lump(b, L, 0).decode('latin1', 'replace')
    out['water_lod_control'] = 'water_lod_control' in ents
    return out


for p in sys.argv[1:]:
    r = report(p)
    wb = r['water_brushes']
    print(json.dumps({**r, 'water_brushes': wb[:6], 'water_brush_count': len(wb)}, ensure_ascii=False, indent=1))
