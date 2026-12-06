"""«Проём / вырез» and map tabs: a hole sketch and a frame left waiting on map A are dropped when the tab of map B
is clicked; Enter and the place where «Вырезать» stood cut nothing in B, and A comes back with its wall whole.
B has a wall of the same size in the same place, so a cut carried over would have somewhere to land.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> [WF_CUT_SCALE=1.25] [WF_CUT_MODE=full] python cut_tabs.py
"""
import os, time
import fixlib as F
from fixlib import check

SCALE = os.environ.get('WF_CUT_SCALE', '1.0')
FULL = os.environ.get('WF_CUT_MODE') == 'full'
TAG = 'cut_tabs' + ('' if SCALE == '1.0' else '_' + SCALE.replace('.', '')) + ('_full' if FULL else '')
# far enough back that the wall stays in sight right of the open tool column at 1.25
CAM = dict(pos=[-120, -900, 110], ang=[4, 90])


def cam(e, pos, ang):
    e.call(cmd='camera', pos=pos, ang=ang)


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click3(e, p, frames=8):
    q = px(e, p)[0]
    e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': 'left'}, frames=frames)
    e.settle(6)


def drag3(e, a, b, frames=14):
    a, b = px(e, a, b)
    e.inp({'move': [a[0] + 5, a[1] + 5]}, {'wait': 3}, {'move': a}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 4}, {'release': 'left'}, frames=8)
    e.settle(6)


def press(e, name, frames=8):
    e.click(name, frames)


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def picked(e):
    return e.call(cmd='brush', op='info')['ids']


def sk(e):
    return e.call(cmd='ui').get('shape') or {}


def same(a, b):
    return bool(a) and bool(b) and os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


def on_screen(e, path, timeout=180):
    t0 = time.time()
    while time.time() - t0 < timeout:
        ok, s = e.try_call(cmd='status')
        if ok and s.get('loaded') and not s.get('busy') and same(s.get('file'), path):
            e.settle(8)
            return s
        time.sleep(0.3)
    raise RuntimeError(f'{path} did not come on screen')


def new(e, name):
    before = e.status().get('file')
    e.call(cmd='new_map', name=name, size='small', ground='grass', time='day', dir=f'{F.MAPS}/{name}', force=True)
    t0 = time.time()
    while time.time() - t0 < 180:
        ok, s = e.try_call(cmd='status')
        if ok and s.get('loaded') and not s.get('busy') and s.get('file') and not same(s.get('file'), before):
            e.settle(8)
            return s['file']
        time.sleep(0.3)
    raise RuntimeError(f'map {name} did not open')


def tab_click(e, path):
    tabs = e.call(cmd='tabs', op='state')['tabs']
    i = next(k for k, t in enumerate(tabs) if same(t['path'], path))
    e.click(f'tab:{i}', frames=6)
    return on_screen(e, path)


def wall(e):
    w = e.call(cmd='brush', op='box', lo=[-128, -32, 0], hi=[128, 32, 192])['created']
    e.key('Escape')
    e.call(cmd='save')
    return w


exe = F.setup({'ui_scale': 1.0, 'simple': not FULL})  # the scale comes from WF_SCALE alone: the two multiply
e = F.Ed(exe, TAG, extra_env={'WF_SCALE': SCALE})
try:
    A = new(e, 'tabs_a')
    WA = wall(e)
    B = new(e, 'tabs_b')
    WB = wall(e)
    tB, uB = text(e, WB), e.status()['undo']
    check(len(e.call(cmd='tabs', op='state')['tabs']) >= 2, 'two map tabs')
    tab_click(e, A)
    tA, uA = text(e, WA), e.status()['undo']
    for way in ('hole', 'frame'):
        cam(e, **CAM)
        e.settle(6)
        if e.rect('daylight:offer_no') is not None:
            e.click('daylight:offer_no', frames=6)
        e.call(cmd='tool', name='select')
        e.settle(4)
        click3(e, (72, -32, 150))
        check(picked(e) == [WA], f'{way}: a click picks the wall of A: {picked(e)}')
        if way == 'hole':
            press(e, 'brush:hole', frames=8)
            drag3(e, (0, -32, 96), (32, -32, 96))
            waiting = sk(e).get('placed')
            go = 'shape:bar:go'
        else:
            press(e, 'brush:cut', frames=8)
            drag3(e, (-60, -32, 40), (40, -32, 140))
            waiting = (e.call(cmd='ui').get('cut') or {}).get('placed')
            go = 'cut:bar:go'
        r = e.rect(go)
        check(waiting and r is not None, f'{way}: waits on the wall of A with «Вырезать» beside it ({waiting}, {r})')
        print(e.shot(f'{way}_a_waiting'))
        tab_click(e, B)
        check(e.rect(go) is None, f'{way}: on B there is no «Вырезать» of A\'s {way}')
        e.key('Enter', frames=10)
        # where «Вырезать» stood on A
        e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, 8)
        e.settle(8)
        s = e.status()
        check(s['undo'] == uB and text(e, WB) == tB, f'{way}: nothing is cut in B ({s["undo"]} steps, was {uB})')
        check(not sk(e).get('placed') and not (e.call(cmd='ui').get('cut') or {}).get('placed'), f'{way}: nothing waits in B')
        print(e.shot(f'{way}_b'))
        e.key('Escape')
        e.key('Escape')
        tab_click(e, A)
        check(e.status()['undo'] == uA and text(e, WA) == tA, f'{way}: A is back with its wall whole ({e.status()["undo"]}, was {uA})')
        check(e.rect(go) is None, f'{way}: the {way} of A did not come back with it')
        e.key('Escape')
        e.key('Escape')
finally:
    e.stop()
F.finish()
