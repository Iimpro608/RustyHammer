"""Adds disp_edit recording to an edits.py (argv[1], rewritten in place)."""
import sys
p = sys.argv[1]
s = open(p, encoding='utf-8').read()


def rep(a, b):
    global s
    assert s.count(a) == 1, a
    s = s.replace(a, b)


rep('''def brush_diff(sw, se, ow, oe, smap, data, new_id):''', '''def _plain_side(side):
    return {k: v for k, v in side.kv if k not in ('id', 'plane', 'uaxis', 'vaxis')}


def disp_changes(sa, sb):
    """[(snapshot side, its dispinfo, owner's dispinfo)] when only the displacement shape or paint of a terrain
    brush changed (same sides, planes, textures and powers); None when anything else changed."""
    xa, xb = sa.sub('side'), sb.sub('side')
    if len(xa) != len(xb):
        return None
    out = []
    for x, y in zip(xa, xb):
        if OE.side_ref(x) != OE.side_ref(y) or _plain_side(x) != _plain_side(y) or not same_texture(x, y):
            return None
        dx, dy = x.sub('dispinfo'), y.sub('dispinfo')
        if len(dx) != len(dy):
            return None
        if dx and OE.disp_fp(dx[0]) != OE.disp_fp(dy[0]):
            if dx[0].get('power') != dy[0].get('power'):
                return None
            out.append((x, dx[0], dy[0]))
    return out


def brush_diff(sw, se, ow, oe, smap, data, new_id):''')

rep('''    rep = dict(removed=0, replaced=0, moved=0, added=0, structures=0, disp=0, groups=[])''',
    '''    rep = dict(removed=0, replaced=0, moved=0, added=0, structures=0, disp=0, terrain=0, groups=[])''')

rep('''    for sid, (owner, sa) in a.items():
        if sid in b:
            sb = b[sid][1]
''', '''    for sid, (owner, sa) in a.items():
        if sid in b and any(x.sub('dispinfo') for x in sa.sub('side')):
            ch = disp_changes(sa, b[sid][1])
            ref = smap.get(sid)
            r = recs.get(ref[0]) if ref else None
            if ch is None:
                rep['disp'] += 1
                if r is not None:
                    new_map[sid] = ref
                continue
            if not ch:
                if r is not None:
                    new_map[sid] = ref
                continue
            if r is None:
                r = dict(id=new_id(), op='disp_edit', key=OE.solid_key(sa), sides=[], when=when)
                recs[r['id']] = r
            for x, dx, dy in ch:
                at = OE.side_ref(x)
                e = next((e for e in r['sides'] if e['side'] == at), None)
                if e is None:
                    # the snapshot still holds the generator's own dispinfo of this side
                    e = dict(side=at, base=OE.disp_fp(dx))
                    r['sides'].append(e)
                elif OE.disp_fp(dx) not in (e['base'], OE.disp_fp(OE.block_from_record('dispinfo', e['dispinfo']))):
                    # the record did not lie on this side (the generator remade it) and the owner shaped it again,
                    # or laid the stored shape on anyway: from now on it counts from the generator's new ground
                    e['base'] = OE.disp_fp(dx)
                if OE.disp_fp(dy) == e['base']:
                    r['sides'].remove(e)
                else:
                    e['dispinfo'] = OE.block_record(dy)
            r['when'] = when
            rep['terrain'] += 1
            if r['sides']:
                new_map[sid] = [r['id'], '']
            else:
                recs.pop(r['id'])
            continue
        if sid in b:
            sb = b[sid][1]
''')

rep('''        else:
            k = r['key']
            out.append(dict(id=r['id'], op=r['op'], total=1, missing=[dict(hash=k['hash'], center=k['center'],
                                                                           size=k['size'], target=k['center'],
                                                                           mats=k['mats'], sides=k['sides'])],
                            solid=r.get('solid')))''', '''        else:
            k = r['key']
            v = dict(id=r['id'], op=r['op'], total=1, missing=[dict(hash=k['hash'], center=k['center'],
                                                                    size=k['size'], target=k['center'],
                                                                    mats=k['mats'], sides=k['sides'])],
                     solid=r.get('solid'))
            if r['op'] == 'disp_edit':
                v['reason'] = st.get('reason', 'missing')
                v['label'] = 'рельеф'
                bad = {x['n'] for x in st['sides']} if st.get('sides') else set(range(len(r['sides'])))
                v['sides'] = [dict(side=x['side'], dispinfo=x['dispinfo']) for n, x in enumerate(r['sides'])
                              if n in bad and 'dispinfo' in x]
                # some sides did lie on: the record lives on and is rebased side by side, not forgotten
                v['partial'] = len(bad) < len(r['sides'])
            out.append(v)''')

rep('''def stale_line(st):
    if st['op'] == 'move_structure':''', '''def stale_line(st):
    if st['op'] == 'disp_edit':
        why = dict(changed='генератор переделал эту землю', power='генератор сменил её густоту').get(st.get('reason'), 'земля не найдена')
        return f'{st["id"]}: рельеф не наложен - {why}; правка хранится, её можно применить всё равно'
    if st['op'] == 'move_structure':''')

rep('''    if b['disp']:
        rep['warnings'].append(f'Дисплейсменты изменены ({b["disp"]}): земля только для чтения, эти правки не сохраняются.')''',
    '''    if b['disp']:
        rep['warnings'].append(f'Рельеф изменён не только кистью ({b["disp"]}): такие правки земли не сохраняются.')''')

rep('''    if any(b[k] for k in ('removed', 'replaced', 'moved', 'added')) or forgotten:''',
    '''    if b.get('terrain'):
        say(f'Рельеф: изменено участков земли {b["terrain"]}.')
    if any(b[k] for k in ('removed', 'replaced', 'moved', 'added')) or forgotten:''')
open(p, 'w', encoding='utf-8', newline='\n').write(s)
print('ok')
