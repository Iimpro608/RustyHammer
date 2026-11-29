"""Adds the disp_edit record to an owner_edits.py (the file given as argv[1], rewritten in place)."""
import sys
p = sys.argv[1]
s = open(p, encoding='utf-8').read()


def rep(a, b):
    global s
    assert s.count(a) == 1, a
    s = s.replace(a, b)


rep("""                  records with the same `entity_ref` are solids of one entity
""", """                  records with the same `entity_ref` are solids of one entity
  disp_edit       key + sides -> terrain shaped by hand: each side (found by material and plane) gets the owner's
                  dispinfo when the generator's own one still has the fingerprint `base`; otherwise the record is
                  reported and kept, and `force` on a side applies it anyway (same power only)
""")
rep("BRUSH_OPS = ('remove_solid', 'replace_solid', 'move_structure', 'add_solid')",
    "BRUSH_OPS = ('remove_solid', 'replace_solid', 'move_structure', 'add_solid', 'disp_edit')")
rep("""def solid_record(b):""", """def side_ref(side):
    \"\"\"A side of a brush by what the generator writes the same every time: material and plane points.\"\"\"
    return dict(material=side.get('material', '').upper(),
                plane=','.join(_hundredths(c) for p in plane_points(side.get('plane', '')) for c in p))


def block_record(b):
    return dict(kv=[[k, v] for k, v in b.kv], subs=[dict(name=x.name, **block_record(x)) for x in b.subs])


def block_from_record(name, rec):
    return Block(name, [(k, v) for k, v in rec['kv']], [block_from_record(x['name'], x) for x in rec['subs']])


def disp_fp(d):
    \"\"\"Fingerprint of a dispinfo block, independent of indentation.\"\"\"
    return fnv64(d.text(0))


def solid_record(b):""")
rep("""    done = dict(remove_solid=0, replace_solid=0, move_structure=0, add_solid=0)""",
    """    done = dict(remove_solid=0, replace_solid=0, move_structure=0, add_solid=0, disp_edit=0)""")
rep("""        it = idx.find(rec['key'])
        if it is None or it['key'].get('disp'):
            stale.append(dict(id=rec['id'], op=op, key=rec['key']))
            continue""", """        if op == 'disp_edit':
            it = idx.find(rec['key'])
            if it is None or not it['key'].get('disp'):
                stale.append(dict(id=rec['id'], op=op, key=rec['key'], reason='missing'))
                continue
            blk = it['block']
            bad, n = [], 0
            for k, sr in enumerate(rec['sides']):
                side = next((x for x in blk.sub('side') if x.sub('dispinfo') and side_ref(x) == sr['side']), None)
                if side is None:
                    bad.append(dict(n=k, reason='missing'))
                    continue
                d = side.sub('dispinfo')[0]
                new = block_from_record('dispinfo', sr['dispinfo'])
                if disp_fp(d) != sr['base']:
                    if not sr.get('force'):
                        bad.append(dict(n=k, reason='changed'))
                        continue
                    if d.get('power') != new.get('power'):
                        bad.append(dict(n=k, reason='power'))
                        continue
                side.subs = [new if x is d else x for x in side.subs]
                n += 1
            if bad:
                stale.append(dict(id=rec['id'], op=op, key=rec['key'], reason=bad[0]['reason'], sides=bad))
            if n:
                a, b = it['span']
                part = top[it['top']][1][a:b]
                repl.setdefault(it['top'], []).append(((a, b), blk.text(len(part) - len(part.lstrip('\\t')))))
                ids[blk.get('id')] = [rec['id'], 0]
                done[op] += 1
            continue
        it = idx.find(rec['key'])
        if it is None or it['key'].get('disp'):
            stale.append(dict(id=rec['id'], op=op, key=rec['key']))
            continue""")
open(p, 'w', encoding='utf-8', newline='\n').write(s)
print('ok')
