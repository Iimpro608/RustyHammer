"""The «Земля» tools on a map just made by «Новая карта» (flat ground, stock materials), as a beginner meets
them, through input: «Красить» shows its palette before the brush reaches the ground and paints; «Авто-краска»
says «здесь уже так» when a click changes nothing; water in a dug pond and on flat ground; a stamp and a ramp
at the edge of the map; new ground over a hole next to sculpted ground meets it without a step.

The control port sets up the map (new_map, a hole) and reads state; every change is a click, a drag or a key.
usage: tnm.py [stage,...]   env TER_SCALE for the UI scale"""
import json, math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403

ONLY = {x for x in (sys.argv[1].split(',') if len(sys.argv) > 1 else []) if x}
MAPS = W + '/maps'
scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'tnm{int(scale * 10)}'


def stage(k):
    return not ONLY or k in ONLY


def rects(e):
    return (e.ui() or {}).get('rects', {})


def wait_rect(e, name, secs=10):
    t0 = time.time()
    while time.time() - t0 < secs:
        r = rects(e).get(name)
        if r:
            return r
        e.settle(4)
    return None


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def click(e, name, frames=6):
    r = wait_rect(e, name, 5)
    if not r:
        check(False, f'«{name}» on screen')
        return False
    e.inp({'move': mid(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
    return True


def tt(e):
    return (e.ui() or {}).get('terrain_tool') or {}


def view(e):
    u = e.ui()
    v, z = u['view_rect'], u.get('zoom') or 1
    return [v[0] * z, v[1] * z, v[2] * z, v[3] * z]


def vp(e, fx, fy):
    v = view(e)
    return [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]


def undo_n(e):
    return e.call(cmd='status').get('undo', 0)


def last_label(e):
    h = e.call(cmd='history').get('undo') or []
    return h[-1].get('label') if h else None


def stroke(e, a, b, ms=1600, n=24):
    steps = [{'move': a}, {'sleep': 120}, {'press': 'left'}]
    for k in range(1, n + 1):
        steps += [{'move': [a[0] + (b[0] - a[0]) * k / n, a[1] + (b[1] - a[1]) * k / n]}, {'sleep': ms // n}]
    steps += [{'release': 'left'}, {'sleep': 100}]
    e.inp(*steps, frames=4)


def click_at(e, p, frames=6):
    e.inp({'move': p}, {'sleep': 150}, {'click': 'left'}, {'sleep': 100}, frames=frames)


def fly(e, x, y, h=1400):
    e.call(cmd='fly', x=x, y=y, height=h)
    e.call(cmd='camera', pitch=-70) if False else None
    e.settle(8)


def heights(e):
    return e.call(cmd='disp', op='info')


import terrain_h as T

MAP = {}


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if rects(e).get('report:ok'):
                click(e, 'report:ok')
            return
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def ter(e):
    save(e)
    return T.Terrain(MAP['path'])


def look_down(e, x, y, up=2600):
    """Camera straight down over (x, y); returns screen(map point) from three hovers of the brush."""
    e.call(cmd='camera', pos=[x, y, up], ang=[89.9, 90])
    e.settle(10)
    v = view(e)
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

    def at(sx, sy, tries=5):
        for k in range(tries):
            e.inp({'move': [sx + 1, sy]}, {'sleep': 60}, {'move': [sx, sy]}, {'sleep': 120}, frames=4)
            p = tt(e).get('at')
            if p is not None:
                return p
            e.settle(4)
        return None

    def first(pts):
        """The first of the screen points with ground under it, and its offset; the view's centre is not the
        camera's axis, so a point 200 px off it can land in a hole the camera looks down at."""
        for (dx, dy) in pts:
            p = at(cx + dx, cy + dy, 3)
            if p is not None:
                return p, dx or dy
        print(e.shot('no_ground'))
        raise RuntimeError(f'no ground round {cx:.0f},{cy:.0f}: at {tt(e).get("at")}')
    a0, _ = first([(0, 0)])
    ax, sx = first([(200, 0), (-200, 0)])
    ay, sy = first([(0, 200), (0, -200)])
    m = [[(ax[0] - a0[0]) / sx, (ay[0] - a0[0]) / sy], [(ax[1] - a0[1]) / sx, (ay[1] - a0[1]) / sy]]
    det = m[0][0] * m[1][1] - m[0][1] * m[1][0]

    def scr(p):
        dx, dy = p[0] - a0[0], p[1] - a0[1]
        return [cx + (m[1][1] * dx - m[0][1] * dy) / det, cy + (-m[1][0] * dx + m[0][0] * dy) / det]
    return scr


def brush(e, code):
    if e.ui().get('tool') != 'Terrain':
        e.inp({'key': '3'}, frames=4)
        click(e, 'tool:Лепить', frames=8)
    click(e, f'terrain:brush:{code}', frames=4)


def hold(e, p, ms=1500):
    e.inp({'move': p}, {'sleep': 150}, {'press': 'left'}, {'sleep': ms}, {'release': 'left'}, {'sleep': 100}, frames=4)


def solids(path):
    """{id: (x0, y0, x1, y1)} of the ground squares, from the file."""
    text = open(path, encoding='utf-8').read()
    out = {}
    for m in re.finditer(r'\n\tsolid\n\t\{\n\t\t"id" "(\d+)"(.*?)\n\t\}', text, re.S):
        if 'dispinfo' not in m.group(2):
            continue
        b = [p for p in T._blocks(m.group(0)) if 'dispinfo' in p]
        p = T.Patch(b[0])
        out[int(m.group(1))] = (p.x0, p.y0, p.x1, p.y1)
    return out


shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
for f in ('settings.json',):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
e = Ed(tag, extra_env={'WF_MAPS_DIR': MAPS}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='поляна', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(6)
    path = e.call(cmd='app', op='state').get('map')
    MAP['path'] = path
    print('map', path)
    t = T.Terrain(path)
    EX = (min(p.x0 for p in t.patches), min(p.y0 for p in t.patches), max(p.x1 for p in t.patches), max(p.y1 for p in t.patches))
    print('ground', EX, 'z', t.height(0, 0))
    print(e.shot('opened'))

    # ------------------------------------------------------------------ 1. «Красить» before the brush is on the ground
    if stage('1'):
        e.inp({'key': '3'}, frames=4)
        ok = click(e, 'tool:Красить', frames=8)
        check(ok and e.ui().get('tool_row') == 'terrain.paint', f'1 «Красить» in hand ({e.ui().get("tool_row")})')
        # the cursor stays on the panel: nothing under it yet
        r = rects(e).get('tool:Красить')
        e.inp({'move': mid(r)}, {'sleep': 400}, frames=6)
        e.settle(6)
        sw = sorted(k for k in rects(e) if k.startswith('paint:swatch:'))
        names = [n for _, n in tt(e).get('swatches') or []]
        print('   palette:', len(names), names[:40])
        check(len(sw) >= 4, f'1 swatches with pictures before any hover: {len(sw)}')
        cyr = [n for n in names if any('а' <= ch <= 'я' or ch == 'ё' for ch in n.lower())]
        check(names and len(cyr) == len(names), f'1 every swatch has a plain Russian name ({len(cyr)}/{len(names)}): {[n for n in names if n not in cyr][:8]}')
        check(not rects(e).get('terrain:paint:second'), '1 no file-name chips')
        print(e.shot('paint_card'))
        # a stroke with a swatch that is not the ground's own
        pal = e.call(cmd='disp', op='palette')
        own = {t for p in pal['pairs'] if p[0].upper() == 'NATURE/BLENDDIRTGRASS001A' for t in p[1:]}
        pick = next((i for i, (tex, _) in enumerate(tt(e)['swatches']) if tex not in own), 0)
        click(e, f'paint:swatch:{pick}', frames=6)
        n0 = undo_n(e)
        stroke(e, vp(e, 0.35, 0.6), vp(e, 0.65, 0.6))
        e.settle(8)
        if tt(e).get('ask'):
            click(e, 'paint:replace:b', frames=6)
            stroke(e, vp(e, 0.35, 0.6), vp(e, 0.65, 0.6))
        note = tt(e).get('note')
        check(undo_n(e) == n0 + 1, f'1 a stroke paints, one step ({last_label(e)}; note {note})')
        print(e.shot('painted'))

    # ------------------------------------------------------------------ 2. «Авто-краска»: a second click says so
    if stage('2'):
        if e.ui().get('tool') != 'Terrain':
            e.inp({'key': '3'}, frames=4)
            click(e, 'tool:Красить', frames=8)
        click(e, 'terrain:brush:auto', frames=6)
        c = vp(e, 0.5, 0.55)
        e.inp({'move': c}, {'sleep': 300}, {'move': [c[0] + 2, c[1]]}, {'sleep': 200}, frames=6)
        n0 = undo_n(e)
        click_at(e, c)
        e.settle(6)
        first = undo_n(e) - n0
        print('   first click wrote', first, 'said', tt(e).get('auto_said'))
        e.inp({'move': [c[0] + 4, c[1]]}, {'sleep': 300}, frames=4)
        ap = e.call(cmd='disp', op='auto')
        print('   plan before the second click:', len(ap['plan']), [p['mat'] for p in ap['plan']][:6])
        n1 = undo_n(e)
        click_at(e, [c[0] + 4, c[1]])
        e.settle(6)
        said = tt(e).get('auto_said') or ''
        check(undo_n(e) == n1 and 'уже так' in said, f'2 a click that changes nothing writes nothing and says so: «{said}»')
        check(wait_rect(e, 'auto:said', 2) is not None, '2 the words are on the card')
        print(e.shot('auto_same'))
        e.inp({'move': vp(e, 0.2, 0.3)}, {'sleep': 300}, frames=4)
        e.key('Escape', frames=4)

    # ------------------------------------------------------------------ 3. water: on flat ground, and in a dug pond
    if stage('3'):
        brush(e, 'lower')
        scr = look_down(e, -1000, 1000)
        z0 = T.Terrain(path).height(-1000, 1000)

        def draw_water(a, b):
            click(e, 'terrain:water', frames=6)
            e.inp({'move': scr(a)}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': scr(b), 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 200}, frames=6)
            e.settle(6)
            return e.call(cmd='water', op='info')
        n0 = undo_n(e)
        w = draw_water((-1500, 1300), (-1250, 1550))
        print('   flat ground:', json.dumps(w, ensure_ascii=False)[:400])
        print(e.shot('water_flat'))
        wl = (w.get('water') or {}).get('level')
        check(undo_n(e) == n0 + 1, f'3 water on flat ground is one step ({last_label(e)})')
        tf = ter(e)
        bed = tf.height(-1375, 1425)
        check(wl is not None and wl < z0 and bed is not None and bed < wl - 24, f'3 on flat ground a pond is dug under the water: ground {z0}, level {wl}, bed {bed}')
        check(abs(tf.height(-1600, 1425) - z0) < 0.01, '3 ground outside the pond untouched')
        ww = w.get('water') or {}
        check(not ww.get('open_at') and not ww.get('warnings'), f'3 the dug pond has a closed bank: open {ww.get("open_at")}, warnings {ww.get("warnings")}')
        if w.get('drawing'):
            e.key('Escape', frames=4)
        # a pond: dig, then draw over the dip
        brush(e, 'lower')
        for k in range(3):
            hold(e, scr((-800, 800)), 1500)
        t3 = ter(e)
        dip = t3.height(-800, 800)
        check(dip < z0 - 40, f'3 dug a dip: {z0} -> {dip}')
        n0 = undo_n(e)
        w = draw_water((-1100, 500), (-500, 1100))
        print('   pond:', json.dumps(w.get('water'), ensure_ascii=False)[:300])
        check(undo_n(e) == n0 + 1, f'3 the pond is one step ({last_label(e)})')
        wl = (w.get('water') or {}).get('level')
        check(wl is not None and dip < wl < z0, f'3 water level in the dip, under the rim: {dip} < {wl} < {z0}')
        print(e.shot('water_pond'))
        e.key('Escape', frames=4)
        e.call(cmd='select', clear=True)

    # ------------------------------------------------------------------ 4. stamp and ramp at the map's edge
    if stage('4'):
        brush(e, 'stamp')
        x1, y1 = EX[2], EX[3]
        scr = look_down(e, x1 - 400, 0)
        click(e, 'terrain:stamp:pit', frames=4)
        n0 = undo_n(e)
        click_at(e, scr((x1 - 60, 0)))
        e.settle(6)
        check(undo_n(e) == n0 + 1, f'4 a pit stamped at the edge is one step ({last_label(e)})')
        t4 = ter(e)
        check(t4.height(x1 - 60, 0) < z0 - 20 if (z0 := T.Terrain(path).height(0, 0)) is not None else False, f'4 the pit went in at the edge: {t4.height(x1 - 60, 0)}')
        e.call(cmd='camera', pos=[x1 - 900, -300, z0 + 500], ang=[20, 10])
        e.settle(10)
        print(e.shot('edge_pit'))
        brush(e, 'ramp')
        scr = look_down(e, x1 - 400, 300)
        # both ends on flat ground: nothing to change, and the card says so
        n0 = undo_n(e)
        click_at(e, scr((x1 - 700, 900)))
        click_at(e, scr((x1 - 300, 900)))
        e.settle(4)
        said = tt(e).get('ramp_said') or ''
        check(undo_n(e) == n0 and 'нечего' in said, f'4 a ramp between equal heights writes nothing and says so: «{said}»')
        # from the pit at the edge up to the field
        n0 = undo_n(e)
        click_at(e, scr((x1 - 600, 300)))
        click_at(e, scr((x1 - 20, 0)))
        e.settle(6)
        r = tt(e)
        print('   ramp to the edge: undo', undo_n(e) - n0, 'ramp_a', r.get('ramp_a'))
        check(undo_n(e) - n0 == 1, '4 a ramp to the very edge is one step')
        check(r.get('ramp_a') is None, '4 ramp tool ready again')
        e.key('Escape', frames=4)

    # ------------------------------------------------------------------ 5. new ground over a hole beside sculpted ground
    if stage('5'):
        sq = solids(path)
        hole = next(i for i, b in sq.items() if b[0] <= 100 <= b[2] and b[1] <= -900 <= b[3])
        hb = sq[hole]
        print('   hole square', hole, hb)
        for side in range(6):
            ok, _ = e.try_call(cmd='disp', op='remove', faces=[[hole, side]])
            if ok:
                break
        e.call(cmd='brush', op='select', brush=hole)
        e.call(cmd='brush', op='delete')
        e.call(cmd='brush', op='clear')
        e.settle(6)
        brush(e, 'raise')
        scr = look_down(e, (hb[0] + hb[2]) / 2, (hb[1] + hb[3]) / 2)
        # raise the ground along the hole's west edge
        a, b = scr((hb[0] - 60, hb[1] + 60)), scr((hb[0] - 60, hb[3] - 60))
        for k in range(2):
            stroke(e, a, b, ms=2500)
        brush(e, 'raise')
        click(e, 'terrain:new', frames=6)
        # a beginner's drag, a little off the hole's corners
        p0, p1 = scr((hb[0] + 24, hb[1] - 20)), scr((hb[2] - 30, hb[3] + 18))
        n0 = undo_n(e)
        e.inp({'move': p0}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': p1, 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 200}, frames=6)
        e.settle(8)
        st = e.call(cmd='disp', op='info')
        print('   new ground:', undo_n(e) - n0, json.dumps((e.ui() or {}).get('terrain_new'), ensure_ascii=False)[:300])
        check(undo_n(e) == n0 + 1, f'5 new ground made in one step ({last_label(e)})')
        t5 = ter(e)
        new = [p for p in t5.patches if abs(p.x0 - hb[0]) < 1 and abs(p.y0 - hb[1]) < 1]
        check(len(new) == 1 and abs(new[0].x1 - hb[2]) < 1 and abs(new[0].y1 - hb[3]) < 1, f'5 the drag went onto the hole edges: {[(p.x0, p.y0, p.x1, p.y1) for p in new]}')
        worst = 0.0
        if new:
            p = new[0]
            for r in range(p.n):
                for c in range(p.n):
                    if r in (0, p.n - 1) or c in (0, p.n - 1):
                        x, y, z = p.pos[r][c]
                        others = [q.height(x, y) for q in t5.patches if q is not p]
                        others = [h for h in others if h is not None]
                        if others:
                            worst = max(worst, min(abs(h - z) for h in others))
        check(new and worst < 0.5, f'5 every border vertex meets the neighbour: worst step {worst:.2f}')
        west = max((p.pos[r][0][2] for p in new for r in range(p.n)), default=0)
        print(f'   west edge top {west:.1f} (raised ground beside it)')
        e.call(cmd='camera', pos=[hb[0] - 700, hb[1] - 500, (west or 0) + 400], ang=[25, 40])
        e.settle(10)
        print(e.shot('new_ground'))
        e.key('Escape', frames=4)

    # ------------------------------------------------------------------ 6. falloff, wheel, mirror, level, erosion, rules
    if stage('6'):
        brush(e, 'raise')
        X, Y = -1100.0, -1100.0
        scr = look_down(e, X, Y, up=3200)
        # wheel over the map: the size shows by the cursor
        e.inp({'move': scr((X, Y))}, {'sleep': 100}, {'wheel': 1}, {'sleep': 100}, frames=3)
        ws = tt(e).get('wheel_said') or ''
        check(ws.startswith('Радиус') and rects(e).get('terrain:wheel_said'), f'6 the wheel shows the new size by the cursor: «{ws}»')
        e.inp({'key_down': 'Shift'}, {'wheel': 1}, {'key_up': 'Shift'}, {'sleep': 100}, frames=3)
        ws = tt(e).get('wheel_said') or ''
        check(ws == f'Сила {tt(e)["strength"]:.0f}' and tt(e)['strength'] == 40, f'6 Shift+wheel: strength by the cursor: «{ws}»')
        e.inp({'wheel': -1}, {'sleep': 50}, frames=2)
        r = tt(e)['radius']
        # falloff pictures: «Во весь круг» raises the rim as much as the middle
        click(e, 'terrain:falloff:flat', frames=4)
        check(tt(e).get('falloff') == 'flat', '6 falloff picked from the pictures')
        n0 = undo_n(e)
        hold(e, scr((X, Y)), 1200)
        t6 = ter(e)
        cz, rz = t6.height(X, Y), t6.height(X + r * 0.8, Y)
        check(undo_n(e) == n0 + 1 and cz > 10 and abs(cz - rz) < 0.15 * cz, f'6 flat falloff: middle {cz:.1f}, 0.8 r {rz:.1f}')
        click(e, 'terrain:falloff:tip', frames=4)
        hold(e, scr((X, Y - 600)), 1200)
        t6 = ter(e)
        cz, rz = t6.height(X, Y - 600), t6.height(X + r * 0.5, Y - 600)
        check(cz > 10 and rz < 0.25 * cz, f'6 tip falloff: middle {cz:.1f}, half radius {rz:.1f}')
        print(e.shot('falloff'))
        click(e, 'terrain:falloff:smooth', frames=4)
        # mirror: a stroke on one side, the same on the other side of the middle
        click(e, 'terrain:mirror:x', frames=4)
        scr = look_down(e, -1000, 150, up=3600)
        e.inp({'move': scr((-1000, 150))}, {'sleep': 200}, frames=3)
        print(e.shot('mirror_ring'))
        n0 = undo_n(e)
        stroke(e, scr((-1000, 50)), scr((-1000, 250)), ms=1500)
        t6 = ter(e)
        l, rr = t6.height(-1000, 150), t6.height(1000, 150)
        check(undo_n(e) == n0 + 1 and l > 10 and abs(l - rr) < 0.5, f'6 mirror X: one step, {l:.2f} here and {rr:.2f} across the middle')
        click(e, 'terrain:mirror:off', frames=4)
        # «Выровнять» to a height taken with the eyedropper from the hill made above
        brush(e, 'flatten')
        click(e, 'terrain:level:pick', frames=4)
        scr = look_down(e, X, Y + 400, up=3200)
        hz = T.Terrain(path).height(X, Y)
        click_at(e, scr((X, Y)))
        lz = tt(e).get('level_z')
        check(lz is not None and abs(lz - hz) < 3 and not tt(e).get('level_pick'), f'6 eyedropper took the height: {lz} (ground {hz:.1f})')
        n0 = undo_n(e)
        hold(e, scr((X, Y + 700)), 2500)
        t6 = ter(e)
        z = t6.height(X, Y + 700)
        check(undo_n(e) == n0 + 1 and z > 0.5 * hz, f'6 flat ground pulled up toward the picked height: {z:.1f} toward {hz:.1f}')
        click(e, 'terrain:level:start', frames=4)
        # erosion: a steep spike settles
        brush(e, 'raise')
        click(e, 'terrain:falloff:tip', frames=4)
        scr = look_down(e, 800, -900, up=2400)
        for k in range(3):
            hold(e, scr((800, -900)), 1500)
        click(e, 'terrain:falloff:smooth', frames=4)
        t6 = ter(e)
        steep0 = max(t6.slope(800 + dx, -900) or 0 for dx in range(-160, 161, 32))
        top0 = t6.height(800, -900)
        brush(e, 'erode')
        n0 = undo_n(e)
        click_at(e, scr((800, -900)))
        t0 = time.time()
        busy_seen = False
        while time.time() - t0 < 15:
            s = tt(e)
            busy_seen |= s.get('erode_busy') is not None
            if s.get('erode_busy') is None and s.get('erode_said'):
                break
            e.settle(3)
        said = tt(e).get('erode_said') or ''
        print(e.shot('eroded'))
        t6 = ter(e)
        steep1 = max(t6.slope(800 + dx, -900) or 0 for dx in range(-160, 161, 32))
        check(undo_n(e) == n0 + 1 and 'Готово' in said, f'6 erosion is one step and says so: «{said}» ({last_label(e)})')
        check(steep1 < steep0 - 0.1, f'6 the spike settled: steepest {steep0:.2f} -> {steep1:.2f}, top {top0:.1f} -> {t6.height(800, -900):.1f}')
        # auto paint by rules: high ground, the whole map, preview then apply
        brush(e, 'auto')
        click(e, 'auto:role:3', frames=4)
        ch = sorted(k for k in rects(e) if k.startswith('auto:choose:') and k != 'auto:choose:none')
        click(e, ch[-1], frames=4)
        top_tex = tt(e)['auto_roles'][3]
        scr = look_down(e, X, Y + 400, up=3200)
        e.inp({'move': scr((X, Y))}, {'sleep': 100}, {'key_down': 'Alt'}, {'click': 'left'}, {'key_up': 'Alt'}, {'sleep': 100}, frames=4)
        print('   «Вершины» from', tt(e)['auto_rules'] if 'auto_rules' in tt(e) else '?')
        click(e, 'auto:all', frames=8)
        ap = e.call(cmd='disp', op='auto')
        check(ap['whole'] and len(ap['plan']) > 0, f'6 «Покрасить всю землю» plans {len(ap["plan"])} squares before writing')
        print(e.shot('auto_all_plan'))
        n0 = undo_n(e)
        click(e, 'auto:apply', frames=8)
        check(undo_n(e) == n0 + 1, f'6 applied in one step ({last_label(e)})')
        pal = e.call(cmd='disp', op='palette')
        print(e.shot('auto_all_done'))

    # ------------------------------------------------------------------ 7. save, open again: the ground and the water come back as saved
    if stage('7'):
        save(e)
        t_saved = T.Terrain(path)
        text = open(path, encoding='utf-8').read()
        e.call(cmd='open', path=path, force=True)
        e.wait_loaded()
        e.settle(6)
        info = e.call(cmd='disp', op='info')
        print('   reopened:', json.dumps(info, ensure_ascii=False)[:200])
        check(len(t_saved.patches) == info.get('patches', len(t_saved.patches)), f'7 every ground square came back ({len(t_saved.patches)})')
        e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
        e.settle(10)
        t_again = T.Terrain(path)
        worst = max((abs(a - b) for p, q in zip(t_saved.patches, t_again.patches) for ra, rb in zip(p.h, q.h) for a, b in zip(ra, rb)), default=0)
        check(len(t_again.patches) == len(t_saved.patches) and worst < 0.01, f'7 saved again unchanged: worst height difference {worst:.4f}')
        check(text.count('"material" "') == open(path, encoding='utf-8').read().count('"material" "'), '7 same faces after the second save')
finally:
    e.stop()
print('FAILS', FAILS)
sys.exit(1 if FAILS else 0)
