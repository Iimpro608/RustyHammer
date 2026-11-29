"""edits.py: a replace_solid record whose brush is back to what the generator wrote (the base VMF of the last
generator run holds a brush with the record's key and the same sides) is dropped instead of kept as a copy; the
brush is a plain generator brush again, so later generator changes to it are no longer overridden.
usage: python replace_back.py <edits.py>   (rewritten in place; a second run changes nothing)"""
import sys

p = sys.argv[1]
s = open(p, encoding='utf-8', newline='').read()
crlf = '\r\n' in s
s = s.replace('\r\n', '\n')
pairs = [
    ('''            if r is not None and r['op'] in ('replace_solid', 'add_solid'):
                r['solid'] = OE.solid_record(sb)
''', '''            if r is not None and r['op'] == 'replace_solid' and generator_has(r['key'], sb):
                recs.pop(r['id'])
                rep['replaced'] += 1
                continue
            if r is not None and r['op'] in ('replace_solid', 'add_solid'):
                r['solid'] = OE.solid_record(sb)
'''),
    ('def brush_diff(sw, se, ow, oe, smap, data, new_id):', '''_GEN = []


def generator_has(key, blk):
    """The generator's base holds a brush with this key whose sides are those of blk."""
    if not _GEN:
        idx = None
        if BASE.exists():
            idx = OE.SolidIndex(OE.split_top(BASE.read_text(encoding='utf-8', errors='replace')))
        _GEN.append(idx)
    idx = _GEN[0]
    if idx is None:
        return False
    return any(same_solid(idx.items[i]['block'], blk) and len(idx.items[i]['block'].sub('side')) == len(blk.sub('side'))
               for i in idx.by_hash.get(key['hash'], ()))


def brush_diff(sw, se, ow, oe, smap, data, new_id):'''),
]
for a, b in pairs:
    if b in s:
        continue
    assert s.count(a) == 1, a[:80]
    s = s.replace(a, b)
if crlf:
    s = s.replace('\n', '\r\n')
open(p, 'w', encoding='utf-8', newline='').write(s)
print('ok', p)
