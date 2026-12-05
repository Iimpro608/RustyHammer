"""The start screen with open tabs listed fits at any scale and in either language: a first window leaves five
tabs with long names (one with unsaved work) and is killed; a window started on the start screen lists them.
No text there is cut or lies over another, the list stays inside the window and above «Последние проекты», the
tab with unsaved work has its dot, and in English no Russian is painted but the maps' own names.
usage: tabs_start_fit.py [scale] [en]"""
import os, re, shutil, sys, time
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
en = 'en' in sys.argv[2:]
tag = 'tabsfit_' + scale.replace('.', '') + ('_en' if en else '')
NAMES = ['Старая мельница у реки с длинным названием', 'Деревня на холме', 'Пещеры под городом — второй вариант',
         'Склад', 'Очень длинное имя карты, которое не помещается в одну строку на маленьком экране']
M = [f'{W}/maps/{n}.vmf' for n in NAMES]
TABS = W + '/tabs'
CYR = re.compile('[Ѐ-ӿ]')
install_copy()
shutil.rmtree(TABS, ignore_errors=True)
if os.path.exists(W + '/settings.json'):
    os.remove(W + '/settings.json')
base = open(TESTMAP, encoding='utf-8').read().replace('\r\n', '\n')
for p in M:
    open(p, 'w', newline='\r\n', encoding='utf-8').write(base)


def same(a, b):
    return bool(a) and bool(b) and os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


def on_screen(e, path, timeout=180):
    t0 = time.time()
    while time.time() - t0 < timeout:
        ok, s = e.try_call(cmd='status')
        if ok and s.get('loaded') and same(s.get('file'), path):
            e.settle(6)
            return s
        time.sleep(0.3)
    raise RuntimeError(f'{path} did not come on screen')


def inside(r, box):
    return r[0] >= box[0] - 0.5 and r[1] >= box[1] - 0.5 and r[2] <= box[2] + 0.5 and r[3] <= box[3] + 0.5


one = two = None
try:
    one = Ed(tag + '_one', {'WF_SCALE': '1.0', 'WF_MAPS_DIR': W + '/maps', 'WF_WINDOW': '1280x800'}, args=(M[0],))
    one.wait_loaded()
    on_screen(one, M[0])
    one.house(op='house', a=[-1000, 700], size='s', rooms=1, turn=0, leaf=False)
    one.settle(6)
    for p in M[1:]:
        one.call(cmd='app', op='dialog_result', kind='open', path=p)
        on_screen(one, p)
    st = one.call(cmd='tabs', op='state')
    check(len(st['tabs']) == len(M) and st['tabs'][0]['unsaved'], f'the first window has {len(M)} tabs, the first with unsaved work ({[(t["title"], t["unsaved"]) for t in st["tabs"]]})')
    one.stop()
    one = None

    env = {'WF_SCALE': scale, 'WF_MAPS_DIR': W + '/maps', 'WF_WINDOW': '1280x800'}
    if en:
        env['WF_LANG'] = 'en'
    two = Ed(tag + '_two', env, args=('--start',))
    end = time.time() + 120
    while time.time() < end and not two.rect('start:tabs'):
        time.sleep(0.5)
    two.settle(10)
    if en:
        two.call(cmd='ui', lines=True)
        two.settle(4)
    u = two.ui()
    rects = u.get('rects') or {}
    window = [0, 0, 1280 / float(scale), 800 / float(scale)]
    tabs_r = rects.get('start:tabs')
    rows = [rects.get(f'start:tab:{i}') for i in range(len(M))]
    check(tabs_r is not None and all(rows), f'the start screen lists all {len(M)} tabs ({sum(1 for r in rows if r)})')
    check(tabs_r is not None and inside(tabs_r, window) and all(inside(r, window) for r in rows if r), f'the list lies inside the window ({tabs_r}, window {window})')
    head = rects.get('start:recent:head')
    check(head is not None and tabs_r is not None and tabs_r[3] <= head[1] + 0.5, f'the list ends above «Последние проекты» ({tabs_r}, heading {head})')
    st = two.call(cmd='tabs', op='state')
    check([t['unsaved'] for t in st['tabs']] == [True] + [False] * (len(M) - 1), f'the first tab has the dot, the others not ({[t["unsaved"] for t in st["tabs"]]})')
    t = u.get('texts') or {}
    cut, over = t.get('cut') or [], t.get('overlap') or []
    check(not cut and not over, f'no text on the start screen is cut or lies over another (cut {[c["text"] for c in cut][:4]}, overlap {[(o["a"], o["b"]) for o in over][:4]})')
    if en:
        lines = t.get('lines')
        own = set(NAMES) | {n + '.vmf' for n in NAMES}
        left = sorted({s for s in (lines or []) if CYR.search(s) and not any(n in s for n in own) and s.strip() not in ('Русский', 'Language / Язык')})
        check(lines is not None and not left, f'no Russian is painted but the maps\' names ({left[:6]})')
    two.shot('start')
    two.stop()
    two = None
except Exception as ex:
    check(False, f'run broke: {ex!r}')
finally:
    for e in (one, two):
        if e:
            try:
                e.shot('end')
            except Exception:
                pass
            e.stop()
print('FAILED:' if FAILS else 'ALL OK', len(FAILS))
sys.exit(1 if FAILS else 0)
