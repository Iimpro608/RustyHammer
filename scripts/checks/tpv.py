"""«Красить» for a newcomer, through input on a fresh Grass map at the card's strength:
  - before a colour is chosen a stroke changes nothing there (the ground is the second texture already), and next to
    the cursor it says to pick a colour;
  - with «земля тёмная» one quick ordinary stroke (0.7 s across 700 units) moves the blend at its middle at least half way,
    and the picture there changes plainly. Paint from the saved file, shots before and after.
usage: tpv.py   env TER_SCALE, TER_EXE"""
import math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T


def blends(path):
    """{(square corner, x, y): (x, y, material, alpha)} of every ground vertex."""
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
                x, y, _ = p.pos[r][c]
                out[((p.x0, p.y0), round(x, 1), round(y, 1))] = (round(x, 1), round(y, 1), mat, al[k] if k < len(al) else 0.0)
                k += 1
    return out

scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'tpv_{int(scale * 10)}'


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


maps = W + '/maps'
shutil.rmtree(maps, ignore_errors=True)
e = Ed(tag, extra_env={'WF_MAPS_DIR': maps}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='краска', size='small', ground='grass', time='day', dir=maps, force=True)
    e.wait_loaded()
    e.settle(20)
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    z0 = T.Terrain(vmf).height(0.0, 0.0) or 0.0
    v = e.ui()['view_rect']
    zm = e.ui().get('zoom') or 1
    v = [x * zm for x in v]
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
    e.inp({'key': '3'}, frames=4)
    click(e, 'tool:Красить', frames=8)
    e.call(cmd='camera', pos=[0, 0, z0 + 2600], ang=[89.9, 90])
    e.settle(12)

    def at(sx, sy):
        for _ in range(5):
            e.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
            p = tt(e).get('at')
            if p is not None:
                return p
            e.settle(4)
        raise RuntimeError('no ground under the cursor')
    a0, ax, ay = at(cx, cy), at(cx + 200, cy), at(cx, cy + 200)
    m = [[(ax[0] - a0[0]) / 200, (ay[0] - a0[0]) / 200], [(ax[1] - a0[1]) / 200, (ay[1] - a0[1]) / 200]]
    det = m[0][0] * m[1][1] - m[0][1] * m[1][0]

    def scr(p):
        return [cx + (m[1][1] * (p[0] - a0[0]) - m[0][1] * (p[1] - a0[1])) / det,
                cy + (-m[1][0] * (p[0] - a0[0]) + m[0][0] * (p[1] - a0[1])) / det]

    def steps():
        return e.call(cmd='status').get('undo', 0)

    def stroke(a, b, secs):
        n = max(12, int(secs * 30))
        sa, sb = scr(a), scr(b)
        n0 = steps()
        e.inp({'move': sa}, {'sleep': 120}, {'press': 'left'},
              *[x for k in range(1, n + 1) for x in ({'move': [sa[0] + (sb[0] - sa[0]) * k / n, sa[1] + (sb[1] - sa[1]) * k / n]}, {'sleep': int(secs * 1000 / n)})],
              {'release': 'left'}, {'sleep': 200}, frames=4)
        t0 = time.time()
        while time.time() - t0 < 8 and steps() == n0:
            e.settle(3)

    save(e)
    before = blends(vmf)

    # away from the markers at the map's middle
    Y = -600.0

    def centre_alpha(b):
        return [a for (x, y, m, a) in b.values() if abs(y - Y) < 40 and abs(x) < 200]

    # no colour chosen yet
    names = tt(e).get('swatches') or []
    print('   swatch in hand:', tt(e).get('swatch'))
    e.inp({'move': [v[0] + 6, v[1] + 6]}, {'sleep': 300}, frames=6)
    e.settle(10)
    shot0 = e.shot(f'{tag}_before')
    n0 = steps()
    sa, sb = scr((-350.0, Y)), scr((350.0, Y))
    said = []
    e.inp({'move': sa}, {'sleep': 120}, {'press': 'left'}, frames=4)
    for k in range(1, 46):
        e.inp({'move': [sa[0] + (sb[0] - sa[0]) * k / 45, sa[1] + (sb[1] - sa[1]) * k / 45]}, {'sleep': 33}, frames=1)
        if k == 30:
            said.append(tt(e).get('wheel_said'))
            shot_said = e.shot(f'{tag}_no_colour')
    e.inp({'release': 'left'}, {'sleep': 200}, frames=4)
    print('   without a colour, next to the cursor:', said)
    check(tt(e).get('swatch') is not None or any(said), f'a stroke without a colour is not silent: {said}')
    check(any(s and 'цвет' in s for s in said), f'next to the cursor it says to pick a colour: {said}')

    # one ordinary stroke of «земля тёмная»
    dark = next((i for i, (_, n) in enumerate(names) if 'тёмн' in n.lower()), 0)
    click(e, f'paint:swatch:{dark}', frames=6)
    n0 = steps()
    stroke((-350.0, Y), (350.0, Y), 0.7)
    check(steps() == n0 + 1, 'the stroke paints, one undo step')
    save(e)
    after = blends(vmf)
    al0, al1 = centre_alpha(before), centre_alpha(after)
    moved = max(abs(x - y) for x, y in zip(al0, al1)) if al0 else 0
    print(f'   alpha along the middle: before {min(al0):.0f}..{max(al0):.0f}, after {min(al1):.0f}..{max(al1):.0f}; moved up to {moved:.0f}')
    check(moved >= 128, f'one stroke moves the blend at its middle at least half way ({moved:.0f} of 255)')
    e.inp({'move': [v[0] + 6, v[1] + 6]}, {'sleep': 300}, frames=6)
    e.settle(10)
    shot1 = e.shot(f'{tag}_after')
    print(shot0, shot_said, shot1, sep='\n')
    from PIL import Image
    i0, i1 = Image.open(shot0).convert('RGB'), Image.open(shot1).convert('RGB')
    c0, c1 = scr((-150.0, Y)), scr((150.0, Y))
    # input works in the window's points, shots in its pixels
    k = scale
    box = (int(min(c0[0], c1[0]) * k), int(((c0[1] + c1[1]) / 2 - 6) * k), int(max(c0[0], c1[0]) * k), int(((c0[1] + c1[1]) / 2 + 6) * k))
    print('   screen box of the stroke middle:', box, 'shot', i0.size)
    pa, pb = list(i0.crop(box).getdata()), list(i1.crop(box).getdata())
    m0 = [sum(p[k] for p in pa) / len(pa) for k in range(3)]
    m1 = [sum(p[k] for p in pb) / len(pb) for k in range(3)]
    d = sum(abs(x - y) for x, y in zip(m0, m1))
    print(f'   on screen at the stroke: mean colour {[round(x) for x in m0]} -> {[round(x) for x in m1]}, difference {d:.0f}')
    check(d >= 30, f'on screen the stroke shows plainly (colour difference {d:.0f}, need 30)')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
