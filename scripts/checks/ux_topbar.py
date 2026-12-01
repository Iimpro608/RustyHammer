"""The top bar and the header of the «Вещи» panel lay out without overlap, through real input.

Top bar, in «Полный» and in «Простой» (switched by a click on the mode switch): the menus come right
after the emblem and before the mode switch; no two of its marks (emblem, menus, mode switch, the saved
note, the view switches or their folded menu, the window icons or «Ещё», gear, help) intersect, and all
of them lie inside the window. The file name is no longer a label of its own: the saved note is short.
«Вещи» header: the switch pieces, the three view buttons and the large catalogue button do not intersect
and stay inside the panel, at the panel's default width and dragged to its narrowest.
Run it with WF_WINDOW=1280x800 too for a narrow window.

usage: ux_topbar.py   (env WF_PORT, WF_SHOTS, WF_TAG; WF_WINDOW for the window size)
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until, png_size

e = Ed()
e.wait_loaded()
e.settle(20)


def scale():
    try:
        return float(os.environ.get('WF_TAG', '').rsplit('_', 1)[-1])
    except ValueError:
        return 1.0


K = scale()


def hits(a, b):
    return a[0] < b[2] - 0.5 and b[0] < a[2] - 0.5 and a[1] < b[3] - 0.5 and b[1] < a[3] - 0.5


def bar_marks(u):
    r = u.get('rects', {})
    em = r.get('top:emblem')
    if not em:
        return {}
    bottom = em[3] + 12
    keep = lambda n: (n.startswith(('top:', 'menu:', 'vt:')) or n in ('mode', 'tool:night')) and n != 'top:menus'
    return {n: v for n, v in r.items() if keep(n) and (v[1] + v[3]) / 2 < bottom}


def check_bar(label):
    e.settle(6)
    u = e.ui()
    p = e.shot(f'top_{label}')
    width = png_size(p)[0] / K
    m = bar_marks(u)
    need = ['top:emblem', 'menu:Файл', 'menu:Места', 'mode', 'top:saved', 'top:help', 'top:settings'] + (['menu:Вид'] if label == 'full' else [])
    miss = [n for n in need if n not in m]
    e.check(not miss, f'{label}: the bar has {", ".join(need)} (missing {miss})')
    if miss:
        return
    menus = [v for n, v in m.items() if n.startswith('menu:')]
    gap = m['menu:Файл'][0] - m['top:emblem'][2]
    e.check(0 <= gap < 24, f'{label}: «Файл» comes right after the emblem (gap {gap:.0f})')
    e.check(m['mode'][0] >= max(v[2] for v in menus) - 0.5, f'{label}: the mode switch comes after the menus ({m["mode"][0]:.0f} >= {max(v[2] for v in menus):.0f})')
    e.check(m['top:saved'][0] >= m['mode'][2] - 0.5, f'{label}: the saved mark follows the mode switch')
    names = sorted(m)
    bad = [(a, b) for i, a in enumerate(names) for b in names[i + 1:] if hits(m[a], m[b])]
    e.check(not bad, f'{label}: no two of {len(names)} bar marks intersect ({bad})')
    out = [(n, [round(x) for x in m[n]]) for n in names if m[n][0] < -0.5 or m[n][2] > width + 0.5]
    e.check(not out, f'{label}: every bar mark lies inside the window 0..{width:.0f} ({out})')
    vb = u.get('viewbar') or {}
    folded = vb.get('folded')
    tog = ['vt:grid', 'vt:snap', 'vt:even', 'vt:terrain', 'vt:markers', 'vt:top']
    if folded:
        e.check('vt:menu' in m, f'{label}: the view switches are folded into one menu on the bar ({vb})')
    else:
        e.check(all(t in m for t in tog) and 'vt:step' in m, f'{label}: all six view switches and the step are on the bar ({[t for t in tog if t not in m]})')
    saved_w = m['top:saved'][2] - m['top:saved'][0]
    e.check(saved_w < 260, f'{label}: the saved mark is short, no file name beside it ({saved_w:.0f} wide)')
    print(f'  {label}: width {width:.0f}, viewbar {vb}')


def mode(simple):
    r = e.mark('mode')
    if r:
        # the left half is «Простой», the right half «Полный»
        x = r[0] + (r[2] - r[0]) * (0.25 if simple else 0.75)
        e.click([x, (r[1] + r[3]) / 2], frames=8)


def header_marks():
    r = e.ui().get('rects', {})
    return {n: v for n, v in r.items() if n in ('seg:Каталог', 'seg:На карте', 'seg:Ресурсы', 'browser:big') or n.startswith('browser:view:')}


def check_header(label):
    e.settle(6)
    u = e.ui()
    m = header_marks()
    v = u.get('view_rect')
    e.shot(f'head_{label}')
    e.check(len(m) >= 4 and 'seg:Каталог' in m and 'browser:big' in m, f'{label}: the header shows the switch and the buttons ({sorted(m)})')
    names = sorted(m)
    bad = [(a, b) for i, a in enumerate(names) for b in names[i + 1:] if hits(m[a], m[b])]
    e.check(not bad, f'{label}: no two header items intersect ({bad})')
    if v:
        p = e.shot(f'head_{label}_w')
        width = png_size(p)[0] / K
        out = [n for n in names if m[n][0] < v[2] - 0.5 or m[n][2] > width + 0.5]
        e.check(not out, f'{label}: every header item lies inside the panel {v[2]:.0f}..{width:.0f} ({out})')
    print(f'  {label}: header ' + ', '.join(f'{n} {[round(x) for x in m[n]]}' for n in names))


mode(False)
check_bar('full')
s = e.mark('seg:Вещи')
if s:
    e.click(centre(s), frames=6)
k = e.mark('seg:Каталог')
if k:
    e.click(centre(k), frames=6)
check_header('full_default')
# the panel dragged to its narrowest by its left edge
v = e.ui().get('view_rect')
if v:
    y = (v[1] + v[3]) / 2
    e.drag([v[2] + 1, y], [v[2] + 400, y], frames=14)
    e.settle(10)
    check_header('full_narrow')
mode(True)
check_bar('simple')
check_header('simple_narrow')
if v:
    v2 = e.ui().get('view_rect')
    e.drag([v2[2] + 1, y], [v[2], y], frames=14)
mode(False)
e.settle(6)
sys.exit(1 if e.done() else 0)
