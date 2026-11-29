"""Built parts in the statistics and the limits estimate, on the sbhouse test map: a room with a door leaf
and a fence; «Статистика карты» → «Мои правки» lists them by kind, the limits window names their brushes
and sides (already inside the brush and side counts), and clicking that line selects those brushes.
usage: h_stats.py [scale]"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'hst_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))
try:
    ed.wait_loaded()
    time.sleep(2)
    l0 = ed.call(cmd='limits', refresh=True)
    ed.house(op='room', a=[-256, -256], b=[128, 64])
    w = next(p for p in ed.house(op='info')['parts'] if p['kind'] == 'wall' and p['a'][1] == -256 and p['b'][1] == -256)
    ed.house(op='opening', ent=w['ent'], u=128, kind='door', leaf=True)
    ed.house(op='fence', a=[-256, -400], b=[128, -400])
    parts = ed.house(op='info')['parts']
    nbr = sum(p['brushes'] for p in parts)

    st = ed.call(cmd='stats')
    built = {b['kind']: (b['parts'], b['brushes']) for b in st['built']}
    check(built.get('Стены', (0,))[0] == 4 and built.get('Ограды', (0,))[0] == 1 and 'Полы' in built, f'stats list built parts by kind: {built}')
    check(sum(b[1] for b in built.values()) == nbr, f'stats brushes = parts brushes: {sum(b[1] for b in built.values())} vs {nbr}')
    check(st['mine']['added'] >= 1, f'the leaf counts as an added thing: {st["mine"]}')

    lm = ed.call(cmd='limits', refresh=True)
    b = lm['built']
    check(b and b['parts'] == len(parts) and b['brushes'] == nbr, f'limits name the built parts: {b}, {len(parts)} parts, {nbr} brushes')
    d_br = lm['doc']['brushes'] - l0['doc']['brushes']
    check(d_br == nbr and lm['doc']['sides'] - l0['doc']['sides'] == b['sides'], f'built brushes and sides are inside the counts: +{d_br} brushes, +{lm["doc"]["sides"] - l0["doc"]["sides"]} sides')
    check(lm['doc']['static_props'] - l0['doc']['static_props'] == 1, 'the leaf counts as a static prop')

    ed.call(cmd='limits', open=True)
    ed.settle(10)
    ed.shot('1_limits')
    ed.click('limits:built')
    ed.settle(6)
    sel = ed.call(cmd='status').get('brush_selection') or ed.call(cmd='brush', op='info')
    print('   selection:', str(sel)[:200])
    ed.call(cmd='limits', open=False)
    ed.call(cmd='run', name='view.stats')
    ed.settle(10)
    ed.click('stats:tab:4')
    ed.settle(6)
    ed.shot('2_stats_mine')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
