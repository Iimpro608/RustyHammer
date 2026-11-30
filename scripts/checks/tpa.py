"""Port requests for lessons' «Показать» do what the clicks do. On a fresh grass map, for «Штамп», «Склон» and «Тропа»:
the shape is laid by clicks (the ground point under each click read from the hover), saved, undone; then the
same is laid by `disp op:stamp_apply|ramp_apply|path_apply` at those points. Both must be one undo step with the
same label and leave the same heights and blends in the saved file; undoing the request gives the file back.
usage: tpa.py   env TER_SCALE, TER_EXE"""
import math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T

scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'tpa{int(scale * 10)}'


def rects(e):
    return (e.ui() or {}).get('rects', {})


def tt(e):
    return (e.ui() or {}).get('terrain_tool') or {}


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def click(e, name, frames=6):
    t0 = time.time()
    while time.time() - t0 < 5:
        r = rects(e).get(name)
        if r:
            e.inp({'move': mid(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
            return True
        e.settle(4)
    check(False, f'«{name}» on screen')
    return False


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 180:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if rects(e).get('report:ok'):
                click(e, 'report:ok')
            return
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def ground(path):
    """{(x, y): (z, material, alpha)} of every ground vertex, rounded to the unit for x, y."""
    text = open(path, encoding='utf-8').read()
    out = {}
    for m in re.finditer(r'\n(\t+)side\n\1\{\n(.*?)\n\1\}\n', text, re.S):
        s = m.group(2)
        if 'dispinfo' not in s:
            continue
        p = T.Patch(s)
        mat = re.search(r'"material" "([^"]+)"', s).group(1).upper()
        al = [x for r in T._rows(s, 'alphas') for x in r]
        k = 0
        for r in range(p.n):
            for c in range(p.n):
                x, y, z = p.pos[r][c]
                out[(round(x), round(y), mat)] = (z, al[k] if k < len(al) else 0.0)
                k += 1
    return out


def differ(a, b):
    keys = set(a) | set(b)
    worst, n = 0.0, 0
    for k in keys:
        if k not in a or k not in b:
            n += 1
            continue
        d = max(abs(a[k][0] - b[k][0]), abs(a[k][1] - b[k][1]) / 255 * 8)
        if d > 0.5:
            n += 1
        worst = max(worst, d)
    return n, worst


maps = W + '/maps'
shutil.rmtree(maps, ignore_errors=True)
e = Ed(tag, extra_env={'WF_MAPS_DIR': maps}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='показать', size='small', ground='grass', time='day', dir=maps, force=True)
    e.wait_loaded()
    e.settle(20)
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    save(e)
    orig = open(vmf, 'rb').read()
    v = e.ui()['view_rect']
    zm = e.ui().get('zoom') or 1
    v = [x * zm for x in v]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    e.inp({'key': '3'}, frames=4)
    click(e, 'tool:Лепить', frames=8)

    def brush(code):
        click(e, f'terrain:brush:{code}', frames=4)

    def cam():
        e.call(cmd='camera', pos=[0, 0, 2400], ang=[89.9, 90])
        e.settle(12)

    def hover(sx, sy):
        for _ in range(5):
            e.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 150}, frames=4)
            p = tt(e).get('at')
            if p is not None:
                return p
            e.settle(4)
        raise RuntimeError('no ground under the cursor')

    def tap():
        e.inp({'click': 'left'}, {'sleep': 150}, frames=6)

    def steps():
        return e.call(cmd='status').get('undo', 0)

    def label():
        h = e.call(cmd='history').get('undo') or []
        return h[-1].get('label') if h else None

    def wait_step(n0):
        t0 = time.time()
        while time.time() - t0 < 8 and steps() == n0:
            e.settle(3)

    def undo_all(n0):
        while steps() > n0:
            e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=4)
            e.settle(4)

    def compare(name, by_clicks, req):
        """by_clicks() returns the request's fields from the clicked points."""
        n0 = steps()
        fields = by_clicks()
        wait_step(n0)
        check(steps() == n0 + 1, f'{name}: clicks make one undo step ({label()})')
        lab = label()
        save(e)
        clicked = ground(vmf)
        undo_all(n0)
        save(e)
        check(open(vmf, 'rb').read() == orig, f'{name}: undoing the clicks gives the file back')
        r = e.call(cmd='disp', op=req, **fields)
        print(f'   {req} {fields} -> {r}')
        check(isinstance(r, dict) and r.get('steps') == 1 and steps() == n0 + 1, f'{name}: the request is one undo step ({r})')
        check(label() == lab, f'{name}: with the clicks\' label ({label()} / {lab})')
        save(e)
        n, worst = differ(clicked, ground(vmf))
        check(n == 0, f'{name}: the request leaves the ground as the clicks did ({n} vertices differ, worst {worst:.2f})')
        undo_all(n0)
        save(e)
        check(open(vmf, 'rb').read() == orig, f'{name}: undoing the request gives the file back')
        cam()

    cam()

    def stamp_clicks():
        brush('stamp')
        click(e, 'terrain:stamp:crater', frames=4)
        p = hover(cx + 40, cy - 30)
        tap()
        t = tt(e)
        return {'kind': 'crater', 'pos': p[:2], 'size': t.get('radius'), 'turn': t.get('stamp_yaw') or 0}
    compare('Штамп', stamp_clicks, 'stamp_apply')

    # the ramp needs a hill under one end; it is laid as its own step before both, so compare only the ramp
    brush('stamp')
    click(e, 'terrain:stamp:hill', frames=4)
    hill_n0 = steps()
    hover(cx - 150, cy)
    tap()
    wait_step(hill_n0)
    save(e)
    orig = open(vmf, 'rb').read()
    cam()

    def ramp_only():
        brush('ramp')
        a = hover(cx - 150, cy)
        tap()
        b = hover(cx + 160, cy + 120)
        tap()
        return {'points': [a[:2], b[:2]], 'width': tt(e).get('ramp_width')}
    compare('Склон', ramp_only, 'ramp_apply')

    def path_clicks():
        brush('path')
        pts = []
        for d in ((-300, 160), (0, 40), (260, -120)):
            pts.append(hover(cx + d[0], cy + d[1])[:2])
            tap()
        click(e, 'path:apply', frames=8)
        return {'points': pts, 'width': tt(e).get('path_width')}
    compare('Тропа', path_clicks, 'path_apply')

    try:
        bad = e.call(cmd='disp', op='path_apply', points=[[0, 0]])
    except RuntimeError as x:
        bad = str(x)
    check(isinstance(bad, str) and 'точк' in bad, f'one point is refused with a reason ({bad})')
    print(e.shot('after'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
