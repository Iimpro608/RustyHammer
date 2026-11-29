"""edits.py on top of disp_edit_edits.py: stale terrain records carry their stored sides to the editor («применить
всё равно»), and a side the owner laid on anyway is rebased onto what the generator makes now.
usage: python disp_edit_force.py <edits.py>   (rewritten in place; a second run changes nothing)"""
import sys

A1 = """                if e is None:
                    # the snapshot still holds the generator's own dispinfo of this side
                    e = dict(side=at, base=OE.disp_fp(dx))
                    r['sides'].append(e)
"""
B1 = """                if e is None:
                    # the snapshot still holds the generator's own dispinfo of this side
                    e = dict(side=at, base=OE.disp_fp(dx))
                    r['sides'].append(e)
                elif OE.disp_fp(dx) not in (e['base'], OE.disp_fp(OE.block_from_record('dispinfo', e['dispinfo']))):
                    # the record did not lie on this side (the generator remade it) and the owner shaped it again,
                    # or laid the stored shape on anyway: from now on it counts from the generator's new ground
                    e['base'] = OE.disp_fp(dx)
"""
A2 = """            if r['op'] == 'disp_edit':
                v['reason'] = st.get('reason', 'missing')
                v['label'] = 'рельеф'
"""
B2 = """            if r['op'] == 'disp_edit':
                v['reason'] = st.get('reason', 'missing')
                v['label'] = 'рельеф'
                bad = {x['n'] for x in st['sides']} if st.get('sides') else set(range(len(r['sides'])))
                v['sides'] = [dict(side=x['side'], dispinfo=x['dispinfo']) for n, x in enumerate(r['sides'])
                              if n in bad and 'dispinfo' in x]
                # some sides did lie on: the record lives on and is rebased side by side, not forgotten
                v['partial'] = len(bad) < len(r['sides'])
"""
for p in sys.argv[1:]:
    s = open(p, encoding='utf-8').read()
    for a, b in ((A1, B1), (A2, B2)):
        if b in s:
            continue
        assert s.count(a) == 1, (p, a[:60])
        s = s.replace(a, b)
    open(p, 'w', encoding='utf-8', newline='\n').write(s)
    print('ok', p)
