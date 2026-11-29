"""Brush records keep terrain: a face made into terrain (or taken back) is a brush change like any other.
- owner_edits.py: solid_record keeps each side's dispinfo, solid_text writes it back.
- edits.py: same_solid sees a dispinfo change; a brush that came from a replace_solid/add_solid record keeps
  going through that record (its whole text with the terrain), not through disp_edit; a generator brush that gains
  or loses terrain is a replace_solid.
usage: python disp_solids.py <edits.py> <owner_edits.py>   (each rewritten in place; a second run changes nothing)"""
import sys


def patch(p, pairs):
    s = open(p, encoding='utf-8', newline='').read()
    crlf = '\r\n' in s
    s = s.replace('\r\n', '\n')
    for a, b in pairs:
        if b in s:
            continue
        assert s.count(a) == 1, (p, a[:80])
        s = s.replace(a, b)
    if crlf:
        s = s.replace('\n', '\r\n')
    open(p, 'w', encoding='utf-8', newline='').write(s)
    print('ok', p)


EDITS, OWNER = sys.argv[1], sys.argv[2]

patch(OWNER, [
    ("""def solid_record(b):
    return dict(sides=[{k: v for k, v in side.kv if k != 'id'} for side in b.sub('side')])
""", """def solid_record(b):
    sides = []
    for side in b.sub('side'):
        rec = {k: v for k, v in side.kv if k != 'id'}
        for d in side.sub('dispinfo'):
            rec['dispinfo'] = block_record(d)
        sides.append(rec)
    return dict(sides=sides)
"""),
    ("""        out += [f'{t}\\t\\t"{k}" "{v}"\\n' for k, v in side.items()]
""", """        out += [f'{t}\\t\\t"{k}" "{v}"\\n' for k, v in side.items() if not isinstance(v, dict)]
        out += [block_from_record(k, v).text(depth + 2) for k, v in side.items() if isinstance(v, dict)]
"""),
])

patch(EDITS, [
    ('''    sa, sb = a.sub('side'), b.sub('side')
    if len(sb) > len(sa):
        return False
''', '''    sa, sb = a.sub('side'), b.sub('side')
    if len(sb) > len(sa):
        return False
    if [OE.disp_fp(d) for s in sa for d in s.sub('dispinfo')] != [OE.disp_fp(d) for s in sb for d in s.sub('dispinfo')]:
        return False
'''),
    ('''        if sid in b and any(x.sub('dispinfo') for x in sa.sub('side')):
            ch = disp_changes(sa, b[sid][1])
            ref = smap.get(sid)
            r = recs.get(ref[0]) if ref else None
''', '''        ref = smap.get(sid)
        r0 = recs.get(ref[0]) if ref else None
        # a brush from a replace_solid/add_solid record carries its terrain in that record
        whole = r0 is not None and r0['op'] in ('replace_solid', 'add_solid')
        if sid in b and any(x.sub('dispinfo') for x in sa.sub('side')) and not whole:
            ch = disp_changes(sa, b[sid][1])
            r = r0
'''),
    ('''            if any(x.sub('dispinfo') for x in sa.sub('side')):
                rep['disp'] += 1
                continue
            r, key = origin(sid, sa)
            m = rigid_between(sa, sb)
''', '''            if any(x.sub('dispinfo') for x in sa.sub('side')) and not whole:
                rep['disp'] += 1
                continue
            r, key = origin(sid, sa)
            if r is None and any(x.sub('dispinfo') for x in sb.sub('side')):
                # a face of a generator brush made into terrain
                nr = dict(id=new_id(), op='replace_solid', key=key, solid=OE.solid_record(sb), when=when)
                recs[nr['id']] = nr
                new_map[sid] = [nr['id'], '']
                rep['replaced'] += 1
                continue
            m = rigid_between(sa, sb)
'''),
    # a removed brush of a replace_solid/add_solid record goes the usual way even with terrain on it
    ('''        if any(x.sub('dispinfo') for x in sa.sub('side')):
            rep['disp'] += 1
            continue
        r, key = origin(sid, sa)
        rep['removed'] += 1
''', '''        if any(x.sub('dispinfo') for x in sa.sub('side')) and not whole:
            rep['disp'] += 1
            continue
        r, key = origin(sid, sa)
        rep['removed'] += 1
'''),
])
