"""Opening a second map in the same session leaves nothing of the first in «Оптимизация».

On a busy sandbox map every tool finds something (hidden faces, small blocks, a door without a portal, small
lamps without a fade distance, the «Модели» list, the summary, a navigation result). Then a clean map is opened
in the same editor: no list, mark, count or result of the first map is shown, and no «Применить» acts on it.

usage: python opt_mapswitch.py"""
import json, os, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

A.W = A.SB + '/sbmapswitch'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wfswitch.exe'
shutil.rmtree(A.W + '/maps', ignore_errors=True)
shutil.rmtree(A.W + '/lad', ignore_errors=True)
os.makedirs(A.SHOTS, exist_ok=True)
A.install_copy(A.BUILT)
LAMP = 'models/props_c17/light_cagelight01_off.mdl'
B = 'BRICK/BRICKWALL001A'


def room(extra_world=(), ents=''):
    w = [((-16, -16, -16), (1040, 1040, 0)), ((-16, -16, 256), (1040, 1040, 272)), ((-16, -16, 0), (0, 1040, 256)), ((1024, -16, 0), (1040, 1040, 256)),
         ((0, -16, 0), (1024, 0, 256)), ((0, 1024, 0), (1024, 1040, 256))] + list(extra_world)
    world = ''.join(A.box(*lo, *hi, B, 1001 + i) for i, (lo, hi) in enumerate(w))
    return ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
            'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + world + '}\n'
            'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"origin" "200 200 8"\n\t"angles" "0 0 0"\n}\n'
            'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 240 220 600"\n\t"origin" "300 300 200"\n}\n' + ents)


def write(name, text):
    d = f'{A.MAPS}/{name}'
    os.makedirs(d)
    open(f'{d}/{name}.vmf', 'w', encoding='utf-8', newline='\r\n').write(text)
    json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{d}/{name}.rhproj', 'w'), indent=1)
    return f'{d}/{name}.vmf'


walls = [((512, 0, 0), (528, 400, 256)), ((512, 464, 0), (528, 1024, 256)), ((512, 400, 112), (528, 464, 256)), ((200, 600, 16), (264, 664, 80))]
ents = ('entity\n{\n\t"id" "200"\n\t"classname" "func_door"\n\t"movedir" "0 90 0"\n\t"speed" "100"\n\t"spawnflags" "256"\n' + A.box(518, 402, 0, 522, 462, 110, 'WOOD/WOODWALL009A', 2001) + '}\n'
        'entity\n{\n\t"id" "210"\n\t"classname" "func_detail"\n' + A.box(150, 550, 0, 314, 714, 16, B, 2101) + '}\n')
for k in range(3):
    ents += f'entity\n{{\n\t"id" "{300 + k}"\n\t"classname" "prop_static"\n\t"model" "{LAMP}"\n\t"origin" "{700 + 40 * k} 300 0"\n\t"angles" "0 0 0"\n}}\n'
busy = write('busy', room(walls, ents))
clean = write('clean', room())


def opt(e, op, **kw):
    return e.call(cmd='opt', op=op, **kw)


def until(f, what, limit=60):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = f()
        if v:
            return v
        time.sleep(0.3)
    check(False, f'timed out: {what}')
    return None


e = A.Ed('switch', args=[busy])
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    opt(e, 'hidden_scan')
    h = until(lambda: (lambda h: h if h['scanned'] and not h['busy'] else None)(opt(e, 'hidden')), 'hidden faces')
    opt(e, 'detail_scan')
    d = until(lambda: (lambda d: d if d['scanned'] and not d['busy'] else None)(opt(e, 'detail')), 'small blocks')
    opt(e, 'portal_scan')
    p = opt(e, 'portal')
    opt(e, 'fade_small')
    f = opt(e, 'fade')
    e.try_call(cmd='opt', op='nav_build')
    n = until(lambda: (lambda n: n if n.get('result') else None)(opt(e, 'nav')), 'the navigation answer') or {}
    print('  nav on the first map:', json.dumps(n.get('result'), ensure_ascii=False)[:200])
    opt(e, 'heavy', open=True, models=True)
    m = until(lambda: (lambda m: m if m['ready'] and m['rows'] else None)(opt(e, 'models')), 'the «Модели» list')
    s = until(lambda: (lambda s: s if s['counts'] and not s['busy'] and s['rev'] == s['now'] else None)(opt(e, 'summary')), 'the summary')
    first = {'hidden': h['count'], 'detail': d['count'], 'portal': p['count'], 'fade': f['count'], 'nav': bool(n.get('result')), 'models': len((m or {}).get('rows', [])), 'summary': (s or {}).get('rows')}
    print('  first map:', json.dumps(first, ensure_ascii=False))
    check(h['count'] > 0 and d['count'] > 0 and p['count'] > 0 and f['count'] > 0 and first['nav'] and first['models'] > 0 and first['summary'],
          'on the first map every tool has something')
    e.settle(6)
    check(True, 'shot ' + e.shot('1_first'))

    e.call(cmd='app', op='open', path=clean, force=True)
    until(lambda: e.call(cmd='status').get('loaded') and 'clean.vmf' in json.dumps(e.call(cmd='app', op='state')), 'the second map open', 300)
    e.settle(10)
    e.key('Escape', frames=6)
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    h2, d2, p2, f2, n2 = opt(e, 'hidden'), opt(e, 'detail'), opt(e, 'portal'), opt(e, 'fade'), opt(e, 'nav')
    check(h2['count'] == 0 and not h2['scanned'] and h2['back'] == 0, f'hidden faces: nothing of the first map ({h2["count"]})')
    check(d2['count'] == 0 and not d2['scanned'], f'small blocks: nothing ({d2["count"]})')
    check(p2['count'] == 0 and not p2['scanned'], f'doors: nothing ({p2["count"]})')
    check(f2['count'] == 0 and not f2.get('note'), f'fade distance: nothing ({f2["count"]}, {f2.get("note")})')
    check(not n2.get('result') and not n2.get('running') and not n2.get('line'), f'navigation: no result, run or line of the first map ({n2.get("result")}, {n2.get("running")})')
    for op in ('hidden_apply', 'detail_apply', 'portal_apply', 'fade_apply'):
        ok, r = e.try_call(cmd='opt', op=op)
        check(not ok or not any(v for k, v in (r or {}).items() if k in ('applied', 'placed', 'changed')), f'{op} does nothing here: {r}')
    m2 = until(lambda: (lambda m: m if m['ready'] else None)(opt(e, 'models')), 'the «Модели» list of the second map')
    check(m2 is not None and m2['rows'] == [] and not any(f['copies'] for f in m2['fixes']), f'«Модели»: the second map\'s own list ({len((m2 or {}).get("rows", []))} rows)')
    s2 = until(lambda: (lambda s: s if s['counts'] and not s['busy'] and s['rev'] == s['now'] else None)(opt(e, 'summary')), 'the summary of the second map')
    check(s2 is not None and s2['rows'] == [], f'the summary is of the second map: {(s2 or {}).get("counts")}')
    for mark in ('opt:summary', 'opt:portal:prev', 'opt:fade:prev', 'opt:hidden:next', 'opt:nav:error'):
        check(e.rect(mark) is None, f'not on screen: {mark}')
    check(True, 'shot ' + e.shot('2_second'))
finally:
    e.stop()
if not A.FAILS:
    shutil.rmtree(A.W + '/maps', ignore_errors=True)
A.finish()
