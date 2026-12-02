"""Reads files out of Source VPK archives (version 1 and 2 directory files), for checks that need a real model or
texture of the game in a sandbox folder. Read-only on the game."""
import os
import struct


def _cstr(b, at):
    end = b.index(b'\0', at)
    return b[at:end].decode('utf-8', 'replace'), end + 1


def index(dir_vpk):
    """{path: (archive index, offset, length, preload bytes)} of one *_dir.vpk."""
    b = open(dir_vpk, 'rb').read()
    sig, ver, tree = struct.unpack_from('<III', b, 0)
    if sig != 0x55AA1234:
        raise ValueError(f'{dir_vpk}: not a VPK')
    at = 12 if ver == 1 else 28
    end_tree = at + tree
    out = {}
    while True:
        ext, at = _cstr(b, at)
        if not ext:
            break
        while True:
            path, at = _cstr(b, at)
            if not path:
                break
            while True:
                name, at = _cstr(b, at)
                if not name:
                    break
                _crc, pre, arc, ofs, ln, _term = struct.unpack_from('<IHHIIH', b, at)
                at += 18
                preload = b[at:at + pre]
                at += pre
                full = (f'{path}/' if path.strip() else '') + f'{name}.{ext}'
                out[full.lower()] = (arc, ofs, ln, preload)
    out['__end__'] = end_tree
    return out


def read(dir_vpk, idx, rel):
    arc, ofs, ln, preload = idx[rel.lower()]
    if arc == 0x7FFF:
        with open(dir_vpk, 'rb') as f:
            f.seek(idx['__end__'] + ofs)
            return preload + f.read(ln)
    part = dir_vpk.replace('_dir.vpk', f'_{arc:03d}.vpk')
    with open(part, 'rb') as f:
        f.seek(ofs)
        return preload + f.read(ln)


def find(vpks, rel):
    for v in vpks:
        if not os.path.isfile(v):
            continue
        idx = index(v)
        if rel.lower() in idx:
            return v, idx
    return None, None
