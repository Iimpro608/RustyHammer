"""The tool column and the tab strip keep apart: with two tabs open, each group's column opened by a click on its
tile lies wholly below the strip and inside the window, and the tabs stay where they were and still switch.
usage: tabs_column.py [scale] [simple]   (without simple: «Полный»)"""
import os, shutil, sys, time
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
simple = 'simple' in sys.argv[2:]
tag = 'tabscol_' + scale.replace('.', '') + ('_s' if simple else '_f')
A = f'{W}/maps/{tag}_a.vmf'
B = f'{W}/maps/{tag}_b.vmf'
install_copy()
shutil.rmtree(W + '/tabs', ignore_errors=True)
if os.path.exists(W + '/settings.json'):
    os.remove(W + '/settings.json')
shutil.copy2(TESTMAP, A)
shutil.copy2(TESTMAP, B)


def same(a, b):
    return bool(a) and bool(b) and os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


def on_screen(path, timeout=180):
    t0 = time.time()
    while time.time() - t0 < timeout:
        ok, s = ed.try_call(cmd='status')
        if ok and s.get('loaded') and same(s.get('file'), path):
            ed.settle(6)
            return s
        time.sleep(0.2)
    raise RuntimeError(f'{path} did not come on screen')


def rects():
    return ed.ui().get('rects') or {}


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


crossed = lambda a, b: a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]

ed = None
try:
    ed = Ed(tag, {'WF_SCALE': scale, 'WF_MAPS_DIR': W + '/maps', 'WF_WINDOW': '1280x800'}, args=(A,))
    ed.wait_loaded()
    on_screen(A)
    if not simple:
        ed.call(cmd='settings', set={'simple': False})
    ed.call(cmd='app', op='dialog_result', kind='open', path=B)
    on_screen(B)
    window = [0, 0, 1280 / float(scale), 800 / float(scale)]
    rs = rects()
    tabs = {k: v for k, v in rs.items() if k.startswith('tab:') and k[4:].isdigit()}
    check(len(tabs) == 2, f'two tabs on the strip ({sorted(tabs)})')
    strip_bottom = max(v[3] for v in tabs.values())
    groups = sorted(k for k in rs if k.startswith('group:') and k.count(':') == 1)
    check(len(groups) >= 3, f'the strip of tool groups is there ({groups})')
    opened = 0
    for g in groups:
        code = g.split(':')[1]
        r = rects().get(g)
        if not r:
            continue
        ed.click_at(*centre(r), frames=8)
        ed.settle(6)
        rs = rects()
        row = rs.get(f'group:row:{code}')
        if not row:
            # a group of one tool takes it at once, without a column
            one = len([k for k in rs if k.startswith(f'group:more:{code}')]) == 0 and code == 'game'
            check(one, f'{code}: a click on the tile opens its column')
            continue
        opened += 1
        # the column's own lines: tool marks across its span (the top bar has tool marks of its own)
        mine = {k: v for k, v in rs.items() if k.startswith('tool:') and v[0] >= row[0] - 1 and v[2] <= row[2] + 1}
        tools = list(mine.values())
        bad = [k for k, v in mine.items() if crossed(v, [0, 0, window[2], strip_bottom]) or v[3] > window[3] + 0.5]
        tabs_now = {k: v for k, v in rs.items() if k.startswith('tab:') and k[4:].isdigit()}
        check(row[1] >= strip_bottom - 0.5 and not bad and tabs_now == tabs,
              f'{code}: the column ({row[1]:.0f}–{row[3]:.0f}, {len(tools)} tools) lies below the tab strip (to {strip_bottom:.0f}) and in the window, tabs unmoved {"" if not bad else bad}')
        if opened == 1:
            ed.shot(f'column_{code}')
        ed.inp({'key': 'Escape'}, frames=4)
        ed.settle(4)
    check(opened >= 1, f'at least one group opened a column ({opened})')
    # the strip still works with a column about
    ed.click_at(*centre(tabs['tab:0']), frames=8)
    on_screen(A)
    check(True, 'a click on the first tab still switches to A')
    ed.shot('end')
except Exception as e:
    check(False, f'run broke: {e!r}')
finally:
    if ed:
        ed.stop()
print('FAILED:' if FAILS else 'ALL OK', len(FAILS))
sys.exit(1 if FAILS else 0)
