"""«Блок» → «Фигуры», through real input at interface scale 1.0. Every step waits on the editor's state.

For a triangle, a rhombus, a star, an arch, a pyramid and a cone, each drawn by one drag over the ground:
- the gallery tile picks the shape, the drag shows its ghost and the count of blocks, the release makes it in
  one undo step: closed convex pieces filling the footprint, as high as the panel says (an arch stands up on
  its footprint, as high as the panel's height), the volume within a tight tolerance of the analytic one;
- a click picks the whole shape; its card is the shape with its own numbers; a number changed on the card
  rebuilds it in one step and Ctrl+Z gives the old one back;
- «Сменить фигуру» in the card puts another shape in the same place and size, one step;
- turned 30°, mirrored and copied (Ctrl+D) it is still that shape with its numbers;
- «Править углы» (flat shapes) with a corner dragged makes it a free outline block: the numbers are gone,
  the corners stay editable; Ctrl+Z gives the shape back;
- «Отрезать по линии» across it makes an ordinary build: no numbers, no recipe left in the saved file;
  Ctrl+Z gives the shape back.
A star is drawn on a wall too and stands out of it. Saved and opened again every piece reads back byte for
byte and every shape is still a shape; a draft build is clean with every block a brush in the BSP.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_figure.py
"""
import math
import re

from free_pipe_lib import *  # noqa: F401,F403
from free_pipe_lib import type_into as lib_type_into

H = 128


def seen(e, mark):
    """Scrolls the right panel with the wheel until `mark` is inside the window, as a reader would."""
    for _ in range(12):
        if e.rect(mark) is None:
            print(e.shot('no_mark'), (card(e).get('title'), picked(e)))
        r = e.wait_rect(mark)
        if 90 < r[1] and r[3] < 860:
            return
        e.inp({'move': [1400, 600]}, {'wait': 2}, {'wheel': -2 if r[3] >= 860 else 2}, {'wait': 4}, frames=4)
    raise RuntimeError(f'{mark} stays out of sight')


def tap(e, mark, frames=4):
    seen(e, mark)
    e.click(mark, frames=frames)


def type_into(e, mark, value):
    seen(e, mark)
    lib_type_into(e, mark, value)


def fig_ui(e):
    return e.call(cmd='ui').get('figure') or {}


def figc(e):
    return card(e).get('figure') or {}


def outl(e):
    return card(e).get('outline') or {}


def fdrag(e, a, b, alt_px=0):
    """The button pressed at world point `a`, dragged to `b`, held there."""
    p, q = px(e, a, b)
    send(e, {'move': [p[0] + 6, p[1] + 4]})
    send(e, {'move': p}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2], 'frames': 8}}, {'drag': {'to': q, 'frames': 8}}, {'wait': 3})
    until(lambda: fig_ui(e).get('shown') is not None)
    if alt_px:
        h0 = block(e).get('height')
        send(e, {'key_down': 'Alt'}, {'wait': 3}, {'drag': {'to': [q[0], q[1] - alt_px], 'frames': 16}}, {'wait': 3})
        until(lambda: block(e).get('height') != h0)
    return q


def box_of(texts):
    lo = [min(G.bounds(t)[0][k] for t in texts) for k in range(3)]
    hi = [max(G.bounds(t)[1][k] for t in texts) for k in range(3)]
    return lo, hi


def near(a, b, tol=0.6):
    return all(abs(x - y) <= tol for x, y in zip(a, b))


def choose(e, code):
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    if block(e).get('shape') != 'figure':
        e.click('block:shape:figure', frames=2)
        until(lambda: block(e).get('shape') == 'figure')
    e.click(f'block:fig:{code}', frames=2)
    until(lambda: fig_ui(e).get('kind') == code)


def outline_len(f):
    """How long the outline of a flat shape is, near enough: each corner goes at most half a unit to a whole one."""
    k, w, d, n = f['kind'], f['w'], f['d'], f['n']
    if k == 'star':
        r = f['a'] / 100
        pts = [((1 if i % 2 == 0 else r) * math.cos(math.pi / 2 + math.pi * i / n), (1 if i % 2 == 0 else r) * math.sin(math.pi / 2 + math.pi * i / n)) for i in range(2 * n)]
        xs, ys = [p[0] for p in pts], [p[1] for p in pts]
        sx, sy = w / (max(xs) - min(xs)), d / (max(ys) - min(ys))
        return sum(math.dist((pts[i][0] * sx, pts[i][1] * sy), (pts[i - 1][0] * sx, pts[i - 1][1] * sy)) for i in range(2 * n))
    if k == 'arch':
        rr = w * f['a'] / 100 / 2
        return 2 * (w + d) + 2 * d + math.pi * rr
    return 2 * (w + d)


def analytic(f):
    """The volume of the shape from its numbers, by formula."""
    k, w, d, h, n = f['kind'], f['w'], f['d'], f['h'], f['n']
    if k in ('tri', 'rhomb'):
        return w * d / 2 * h
    if k == 'pyr':
        # four sides fill the footprint, other counts stand in its ellipse
        base = w * d if n == 4 else n / 2 * (w / 2) * (d / 2) * math.sin(2 * math.pi / n)
        return base * h / 3
    if k == 'cone':
        return n / 2 * (w / 2) * (d / 2) * math.sin(2 * math.pi / n) * h / 3
    if k == 'star':
        # 2n triangles between the middle, a tip and a hollow; stretched to the footprint
        r = f['a'] / 100
        pts = [((1 if i % 2 == 0 else r) * math.cos(math.pi / 2 + math.pi * i / n), (1 if i % 2 == 0 else r) * math.sin(math.pi / 2 + math.pi * i / n)) for i in range(2 * n)]
        xs, ys = [p[0] for p in pts], [p[1] for p in pts]
        sx, sy = w / (max(xs) - min(xs)), d / (max(ys) - min(ys))
        area = n * r * math.sin(math.pi / n) * sx * sy
        return area * h
    if k == 'arch':
        # the arch stands up: w along, d up, h across; the opening is a rectangle under a polygon vault
        ow, top, m = w * f['a'] / 100, d * f['b'] / 100, n
        rr = ow / 2
        ys = d - top - rr
        vault = m / 2 * rr * rr * math.sin(math.pi / m)
        return (w * d - ow * ys - vault) * h
    return None


# on the block grid, so the drag's corners are the footprint's
SPOTS = {'tri': ((-1024, -576), (-768, -352)), 'rhomb': ((-640, -576), (-384, -352)), 'star': ((-256, -576), (0, -352)),
         'arch': ((128, -480), (448, -416)), 'pyr': ((544, -576), (800, -352)), 'cone': ((-128, -1008), (128, -784))}
NUMS = {'tri': ('a', 0, 0.0), 'star': ('n', 6, 6), 'arch': ('a', 60, 60.0), 'pyr': ('n', 5, 5), 'cone': ('n', 24, 24)}
SWITCH = {'tri': 'trap', 'rhomb': 'poly', 'star': 'cross', 'arch': 'sector', 'pyr': 'frustum', 'cone': 'ball'}
FLAT = {'tri', 'rhomb', 'star', 'arch'}

exe = F.setup()
e = F.Ed(exe, 'free_figure')
made = {}
try:
    e.new_map('figure', size='small')
    # the light offer in the corner would catch clicks meant for the shapes behind it
    until(lambda: e.rect('daylight:offer_no') is not None, 3)
    if e.rect('daylight:offer_no'):
        e.click('daylight:offer_no', frames=4)
    CAM = dict(pos=[0, -1700, 900], ang=[33, 90])
    e.call(cmd='camera', **CAM)
    e.call(cmd='tool', name='block')
    until(lambda: e.call(cmd='ui').get('tool') == 'Block')
    type_into(e, 'block:height', H)
    until(lambda: block(e).get('height') == H)
    choose(e, 'tri')
    check(all(e.rect(f'block:fig:{k}') for k in ('tri', 'rhomb', 'trap', 'poly', 'star', 'arrow', 'cross', 'sector', 'arch', 'pyr', 'frustum', 'cone', 'ball')),
          'the gallery shows all thirteen shapes')
    print(e.shot('0_gallery'))

    for code, (a, b) in SPOTS.items():
        name = code
        choose(e, code)
        if code == 'star':
            check(e.rect('block:fig_n') is not None and e.rect('block:fig_a') is not None, 'the star offers its rays and hollows in the panel')
        u0 = undo_n(e)
        fdrag(e, (a[0], a[1], 0), (b[0], b[1], 0))
        fu = fig_ui(e)
        check(fu.get('why') is None and fu.get('pieces'), f'{name}: the drag shows a shape that can be made, and its blocks: {fu}')
        check(e.rect('block:fig_pieces') is not None, f'{name}: the count of blocks is in the panel')
        if code in ('star', 'arch'):
            print(e.shot(f'1_{code}_ghost'))
        release(e)
        until(lambda: undo_n(e) == u0 + 1 and len(picked(e)) >= 1)
        check(undo_n(e) == u0 + 1, f'{name}: made in one undo step')
        parts = sorted(picked(e))
        texts = [text(e, i) for i in parts]
        proper(name, texts)
        until(lambda: figc(e).get('kind') is not None)
        f = figc(e)
        check(f.get('kind') == code and card(e).get('title') == f and True or f.get('kind') == code, f'{name}: the card is the shape: {card(e).get("title")} {f.get("kind")}')
        check(len(parts) == f.get('pieces') == fu.get('pieces'), f'{name}: as many blocks as the panel said: {len(parts)} {f.get("pieces")} {fu.get("pieces")}')
        lo, hi = box_of(texts)
        x0, y0, x1, y1 = min(a[0], b[0]), min(a[1], b[1]), max(a[0], b[0]), max(a[1], b[1])
        if code == 'arch':
            check(abs(f['w'] - (x1 - x0)) < 0.6 and abs(f['h'] - (y1 - y0)) < 0.6, f'the arch: as long and as thick as the footprint: {f}')
        else:
            check(abs(f['w'] - (x1 - x0)) < 0.6 and abs(f['d'] - (y1 - y0)) < 0.6 and near(f['origin'], (x0, y0, 0)), f'{name}: the shape takes the footprint dragged: {f}')
        if code == 'cone':
            # a polygon in the footprint's ellipse
            ok = x0 - 0.6 <= lo[0] and hi[0] <= x1 + 0.6 and y0 - 0.6 <= lo[1] and hi[1] <= y1 + 0.6 and hi[0] - lo[0] > 0.95 * (x1 - x0)
        else:
            ok = near(lo[:2], (x0, y0)) and near(hi[:2], (x1, y1))
        check(ok and abs(lo[2]) < 0.6 and abs(hi[2] - H) < 0.6, f'{name}: on the ground, filling the footprint dragged, {H} high: {lo} {hi}')
        vol = sum(G.volume(t) for t in texts)
        want = analytic(f)
        tol = (0.5 * outline_len(f) * f['h'] / want + 1e-6) if code in FLAT else 1e-4
        check(want and abs(vol - want) <= want * tol and abs(f.get('volume') - want) <= want * 1e-6, f'{name}: the volume {vol:.0f} against the formula {want and round(want)} (card {f.get("volume") and round(f.get("volume"))}), within {tol * 100} %')
        print(e.shot(f'1_{code}_card'))
        made[code] = (parts, (x0 + 30, y0, 40) if code == 'arch' else ((x0 + x1) / 2, (y0 + y1) / 2, H * 0.6) if code == 'cone' else ((x0 + x1) / 2, y0 + 2, H / 2), (x0, y0, x1, y1))
        if code == 'arch':
            check(f.get('up') is True and abs(f['d'] - H) < 0.6, f'the arch stands up, as high as the panel height: {f}')
        # the card's own number
        keys(e, 'Escape')
        whole_pick = pick(e, made[code][1])
        until(lambda: figc(e).get('kind') == code)
        if code in NUMS:
            key, typed, want_v = NUMS[code]
            n0 = undo_n(e)
            type_into(e, f'brush:fig_{key}', typed)
            until(lambda: undo_n(e) == n0 + 1)
            until(lambda: figc(e).get(key) == want_v)
            g = figc(e)
            proper(f'{name} {key}={typed}', [text(e, i) for i in picked(e)])
            v2 = sum(G.volume(text(e, i)) for i in picked(e))
            w2 = analytic(g)
            tol2 = (0.5 * outline_len(g) * g['h'] / w2 + 1e-6) if code in FLAT else 1e-4
            check(g.get(key) == want_v and undo_n(e) == n0 + 1 and abs(v2 - w2) <= w2 * tol2, f'{name}: «{key}» {typed} on the card rebuilds it in one step: {g.get(key)} volume {v2:.0f} of {w2:.0f}')
            if code == 'star':
                print(e.shot('2_star_six'))
            if undo_n(e) != n0 + 1:
                raise RuntimeError(f'{name}: the number was refused: {e.call(cmd="ui").get("last")}')
            keys(e, 'z', ctrl=True)
            until(lambda: undo_n(e) == n0)
            pick(e, made[code][1])
            until(lambda: figc(e).get(key) == f.get(key))
            check(figc(e).get(key) == f.get(key), f'{name}: Ctrl+Z gives the old number back')
            keys(e, 'y', ctrl=True)
            until(lambda: undo_n(e) == n0 + 1)
            pick(e, made[code][1])
            until(lambda: figc(e).get(key) == want_v)
            check(figc(e).get(key) == want_v, f'{name}: Ctrl+Y brings the new number back')
            keys(e, 'z', ctrl=True)
            until(lambda: undo_n(e) == n0)
            pick(e, made[code][1])
            until(lambda: figc(e).get(key) == f.get(key))
        else:
            n0 = undo_n(e)
            type_into(e, 'brush:fig_w', 6)
            until(lambda: undo_n(e) == n0 + 1)
            until(lambda: abs(figc(e).get('w', 0) - round(6 * M)) < 0.6)
            lo2, hi2 = box_of([text(e, i) for i in picked(e)])
            check(abs((hi2[0] - lo2[0]) - round(6 * M)) < 0.6 and abs((lo2[0] + hi2[0]) / 2 - (lo[0] + hi[0]) / 2) < 0.6, f'{name}: «Ширина» 6 m: as wide, the middle kept: {lo2} {hi2}')
            keys(e, 'z', ctrl=True)
            until(lambda: undo_n(e) == n0)
            pick(e, made[code][1])
        # another shape in its place
        n0 = undo_n(e)
        other = SWITCH[code]
        tap(e, f'brush:fig:{other}', frames=4)
        until(lambda: undo_n(e) == n0 + 1)
        until(lambda: figc(e).get('kind') == other)
        st = [text(e, i) for i in picked(e)]
        proper(f'{name} → {other}', st)
        lo3, hi3 = box_of(st)
        inside = all(lo3[k] >= min(lo[k], hi[k]) - 0.6 for k in range(3)) and all(hi3[k] <= max(lo[k], hi[k]) + 0.6 for k in range(3)) and (hi3[0] - lo3[0]) > 0.9 * (hi[0] - lo[0])
        check(figc(e).get('kind') == other and inside, f'{name}: «Сменить фигуру» → {other}: the same place and size, one step: {lo3} {hi3}')
        if code == 'star':
            print(e.shot('3_star_to_cross'))
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == n0)
        pick(e, made[code][1])
        until(lambda: figc(e).get('kind') == code)
        check(figc(e).get('kind') == code, f'{name}: Ctrl+Z: the shape again')
        # turned, mirrored, copied
        n0 = undo_n(e)
        u_was = figc(e).get('u')
        type_into(e, 'brush:turn', 30)
        until(lambda: undo_n(e) == n0 + 1)
        until(lambda: figc(e).get('u') not in (None, u_was) or outl(e).get('editable') is False)
        g = figc(e)
        u = g.get('u') or [1, 0, 0]
        turned = (abs(u[0] - math.cos(math.radians(30))) < 1e-6 and abs(u[1] - math.sin(math.radians(30))) < 1e-6) if code != 'arch' else abs(math.atan2(u[1], u[0]) - math.radians(30)) < 1e-6
        check(g.get('kind') == code and turned, f'{name}: turned 30°: still the shape with its numbers, its frame turned: {g.get("kind")} {u}')
        proper(f'{name} turned', [text(e, i) for i in picked(e)])
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == n0)
        pick(e, made[code][1])
        until(lambda: figc(e).get('u') == u_was)
        n0 = undo_n(e)
        e.click('bar:arrange', frames=6)
        e.click('arrange:sel.mirror_x', frames=6)
        until(lambda: undo_n(e) == n0 + 1)
        until(lambda: figc(e).get('kind') is not None or outl(e).get('editable') is not None)
        check(figc(e).get('kind') == code, f'{name}: mirrored: still the shape: {figc(e).get("kind")} outline {outl(e).get("editable")}')
        if code in NUMS:
            # a mirrored shape still takes new numbers
            key, typed, want_v = NUMS[code]
            n1 = undo_n(e)
            type_into(e, f'brush:fig_{key}', typed)
            until(lambda: undo_n(e) == n1 + 1)
            check(figc(e).get(key) == want_v, f'{name}: mirrored, then «{key}» {typed}: rebuilt: {figc(e).get(key)}')
            keys(e, 'z', ctrl=True)
            until(lambda: undo_n(e) == n1)
            pick(e, made[code][1])
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == n0)
        parts = sorted(pick(e, made[code][1]))
        until(lambda: figc(e).get('kind') == code)
        n0 = undo_n(e)
        keys(e, 'd', ctrl=True)
        until(lambda: undo_n(e) == n0 + 1 and set(picked(e)).isdisjoint(parts))
        copy = sorted(picked(e))
        until(lambda: figc(e).get('kind') is not None)
        check(figc(e).get('kind') == code and len(copy) == len(parts) and owner(e, copy[0]) != owner(e, parts[0]), f'{name}: Ctrl+D: a shape of its own: {figc(e).get("kind")} {len(copy)}')
        keys(e, 'Delete')
        until(lambda: all(text(e, i) is None for i in copy))
        check(all(text(e, i) for i in parts) and undo_n(e) == n0 + 2, f'{name}: Del takes the copy away whole')
        parts = sorted(pick(e, made[code][1]))
        until(lambda: figc(e).get('kind') == code)
        made[code] = (parts,) + made[code][1:]
        # corners by hand: a free outline from then on
        if code in FLAT:
            check(e.rect('brush:outline_edit') is not None, f'{name}: «Править углы» is offered')
            n0 = undo_n(e)
            tap(e, 'brush:outline_edit', frames=4)
            until(lambda: ((e.call(cmd='ui').get('outline') or {}).get('edit') or {}).get('points'))
            ed = e.call(cmd='ui')['outline']['edit']
            g = figc(e) or f
            o, uu, vv, nn = g['origin'], g['u'], g['v'], g['normal']
            if g.get('up'):
                at = lambda p: [o[k] + uu[k] * p[0] + vv[k] * p[1] + nn[k] * (ed['z'][1] + 0.5) for k in range(3)]
            else:
                at = lambda p: [p[0], p[1], ed['z'][1] + 0.5]
            pts = ed['points']
            k0 = max(range(len(pts)), key=lambda i: -pts[i][1] * 1000 + pts[i][0]) if code != 'arch' else 0
            src = at(pts[k0])
            dst = [src[0] - 32, src[1], src[2]] if code != 'arch' else [src[0] - 32 * uu[0], src[1] - 32 * uu[1], src[2]]
            p, q = px(e, src, dst)
            send(e, {'move': [p[0] + 3, p[1] + 2]}, {'wait': 2})
            send(e, {'move': p}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': q, 'frames': 10}}, {'wait': 3}, {'release': 'left'}, {'wait': 3})
            until(lambda: undo_n(e) == n0 + 1, 8)
            check(undo_n(e) == n0 + 1, f'{name}: a corner dragged: one step')
            if code == 'star':
                print(e.shot('4_star_corner'))
            keys(e, 'Escape')
            until(lambda: e.call(cmd='ui').get('tool') == 'Select')
            got = sorted(pick(e, made[code][1]))
            until(lambda: outl(e).get('editable') is not None)
            check(not figc(e) and outl(e).get('editable') is True and card(e).get('title') == 'Блок по контуру', f'{name}: now a free outline block, its corners still edited: {card(e).get("title")} {outl(e).get("editable")}')
            keys(e, 'z', ctrl=True)
            until(lambda: undo_n(e) == n0)
            pick(e, made[code][1])
            until(lambda: figc(e).get('kind') == code)
            check(figc(e).get('kind') == code, f'{name}: Ctrl+Z: the shape and its numbers again')
        # a cut: an ordinary build
        x0, y0, x1, y1 = made[code][2]
        cx = (x0 + x1) / 2
        e.call(cmd='camera', pos=[cx, (y0 + y1) / 2 - 600, 900], ang=[55, 90])
        until(lambda: True, 0.3)
        pick(e, (cx, (y0 + y1) / 2, H) if code not in ('arch', 'pyr', 'cone') else made[code][1])
        until(lambda: figc(e).get('kind') == code)
        tap(e, 'brush:clip', frames=2)
        until(lambda: e.call(cmd='ui').get('tool') == 'Clip')
        u1 = undo_n(e)
        if code in ('pyr', 'cone'):
            line = [((cx - 20), y0 + 40, 20), ((cx + 20), y0 + 40, 20)]
        elif code == 'arch':
            line = [(x0 + 30, y0, H - 4), (x0 + 30, y0, 30)]
        elif code == 'star':
            line = [(cx - 6, (y0 + y1) / 2 - 20, H), (cx - 6, (y0 + y1) / 2 + 20, H)]
        else:
            line = [(cx + 10, (y0 + y1) / 2 - 20, H), (cx + 10, (y0 + y1) / 2 + 20, H)]
        for p3 in line:
            q = px(e, p3)[0]
            stage = (e.call(cmd='ui').get('cutline') or {}).get('stage')
            send(e, {'move': [q[0] + 6, q[1] + 4]})
            send(e, {'move': q})
            send(e, {'click': 'left'})
            until(lambda: (e.call(cmd='ui').get('cutline') or {}).get('stage') != stage)
        c = e.call(cmd='ui').get('cutline') or {}
        check(c.get('stage') == 2 and c.get('pieces', 0) >= 1, f'{name}: the line crosses it: {c}')
        keys(e, 'Enter')
        until(lambda: undo_n(e) == u1 + 1)
        e.call(cmd='camera', **CAM)
        until(lambda: True, 0.3)
        pick(e, made[code][1])
        until(lambda: (card(e).get('round') or outl(e)) is not None)
        r_ed = (card(e).get('round') or {}).get('editable')
        check(not figc(e) and outl(e).get('editable') in (None, False) and r_ed in (None, False) and e.rect('brush:outline_plain') is not None,
              f'{name}: cut: an ordinary build, no numbers: {card(e).get("title")} {figc(e)} {outl(e).get("editable")} {r_ed}')
        e.call(cmd='save_as', path=F.MAPS + f'/cut_{code}.vmf')
        cut_text = open(F.MAPS + f'/cut_{code}.vmf', encoding='utf-8').read()
        # the cut shape's entity is the one with plain keys; the others keep theirs
        plain = re.findall(r'"rh_figure" "plain"', cut_text)
        check(len(plain) == 1, f'{name}: in the saved file its numbers are gone, the recipe too: {len(plain)} plain')
        keys(e, 'Escape')
        keys(e, 'z', ctrl=True)
        until(lambda: undo_n(e) == u1)
        pick(e, made[code][1])
        until(lambda: figc(e).get('kind') == code)
        check(figc(e).get('kind') == code, f'{name}: Ctrl+Z: the shape again')
        made[code] = (sorted(picked(e)),) + made[code][1:]
        keys(e, 'Escape')

    # a star on a wall
    e.call(cmd='brush', op='box', lo=[-1000, 100, 0], hi=[-400, 132, 384])
    e.call(cmd='camera', pos=[-700, -700, 300], ang=[8, 90])
    until(lambda: True, 0.3)
    choose(e, 'star')
    u0 = undo_n(e)
    fdrag(e, (-960, 100, 64), (-704, 100, 320))
    check(fig_ui(e).get('face') is not None and abs((fig_ui(e).get('face') or [0, 0, 0])[1] + 1) < 1e-6, f'the drag on the wall draws in its plane: {fig_ui(e).get("face")}')
    print(e.shot('5_wall_ghost'))
    release(e)
    until(lambda: undo_n(e) == u0 + 1)
    wall_star = sorted(picked(e))
    wt = [text(e, i) for i in wall_star]
    proper('star on the wall', wt)
    lo, hi = box_of(wt)
    check(near(lo, (-960, 100 - H, 64)) and near(hi, (-704, 100, 320)), f'the star stands {H} out of the wall over the footprint: {lo} {hi}')
    until(lambda: figc(e).get('kind') == 'star')
    check(figc(e).get('kind') == 'star' and abs(figc(e)['normal'][1] + 1) < 1e-6, f'its card is a star on the wall: {figc(e).get("normal")}')
    print(e.shot('5_wall_star'))
    keys(e, 'Escape')

    # saved, opened again, built
    e.call(cmd='camera', **CAM)
    keep = {i: text(e, i) for parts, *_ in made.values() for i in parts}
    keep.update({i: text(e, i) for i in wall_star})
    # the cuts above were saved as copies of their own: this is saved under a name of its own too
    path = F.MAPS + '/figure_all.vmf'
    r = e.call(cmd='save_as', path=path)
    e.call(cmd='open', path=path)
    e.wait_loaded()
    e.call(cmd='camera', **CAM)
    differ = [(i, text(e, i) is None) for i, t in keep.items() if text(e, i) != t]
    check(not differ, f'opened again: every piece reads back byte for byte ({len(keep)}): {differ[:8]}')
    if differ and text(e, differ[0][0]):
        import difflib
        print('\n'.join(list(difflib.unified_diff(keep[differ[0][0]].splitlines(), text(e, differ[0][0]).splitlines(), lineterm=''))[:30]))
    for code, (parts, at, _) in made.items():
        e.call(cmd='brush', op='select', ids=parts)
        until(lambda: sorted(picked(e)) == sorted(parts))
        until(lambda: figc(e).get('kind') is not None)
        check(figc(e).get('kind') == code, f'{code}: opened again it is still the shape with its numbers: {card(e).get("title")} {sorted(picked(e))[:4]} {sorted(parts)[:4]}')
    e.call(cmd='save')
    again = open(path, encoding='utf-8').read()
    e.call(cmd='open', path=path)
    e.wait_loaded()
    e.call(cmd='save')
    check(open(path, encoding='utf-8').read() == again, 'saved again without changes: the file is byte for byte the same')
    print(e.shot('6_all'))
    bsp = G.draft_build(e, F, check)
    if bsp:
        solids = sum(1 for s in G.solids_of(open(path, encoding='utf-8', errors='replace').read()).values() if 'dispinfo' not in s)
        nb = G.bsp_brushes(bsp)
        check(nb == solids, f'every block is a brush in the BSP: {nb} brushes for {solids} blocks')
finally:
    e.stop()
F.finish()
