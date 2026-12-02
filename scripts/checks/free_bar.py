"""The bar over a selection («Проём… / Наклейка… / Материал… / Расставить») never lies over the selection or
its handles, through real input: a block, a wall of a house and a pipe, each picked by a click and seen
from above at an angle, from straight in front, and close. For each the bar is shown, it is clear of the
selection's box on screen and of every handle, and the topmost grip (the top face's, or the
front's when the top is seen edge on) pressed and dragged while the bar is shown moves its face in one step
(Ctrl+Z puts it back).
The bar is only where its actions make sense: with the pipe picked it goes in «Оптимизация» (Alt+7) and comes
back in «Всё» (Alt+1), and it is gone while a cordon or new water is being drawn.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_bar.py
"""
import math
from free_pipe_lib import *  # noqa: F401,F403

CAMS = {
    'above': dict(pos=[0, -700, 520], ang=[36, 90]),
    'front': dict(pos=[0, -620, 90], ang=[2, 90]),
    'close': dict(pos=[0, -330, 260], ang=[34, 90]),
}


def hd(e):
    return e.call(cmd='ui').get('handles') or {}


def crossed(a, b):
    return a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]


def screen_box(e, ids):
    ts = [text(e, i) for i in ids]
    lo = [min(G.bounds(t)[0][k] for t in ts) for k in range(3)]
    hi = [max(G.bounds(t)[1][k] for t in ts) for k in range(3)]
    pts = [[(lo, hi)[(k >> a) & 1][a] for a in range(3)] for k in range(8)]
    ps = [p for p in px(e, *pts) if p]
    if not ps:
        print('no box on screen', ids, lo, hi, px(e, *pts))
    return [min(p[0] for p in ps), min(p[1] for p in ps), max(p[0] for p in ps), max(p[1] for p in ps)], lo, hi


def case(e, name, at, cam_name, solids=None):
    """`solids`: the brushes of the selection now, when the click picks a thing (a part of a house) rather
    than blocks."""
    tag = f'{name}, {cam_name}'
    e.call(cmd='camera', **CAMS[cam_name])
    until(lambda: True, 0.3)
    ids = pick(e, at)
    if solids:
        check(ids and set(ids) <= set(solids()), f'{tag}: the click picks the wall: {ids}')
        ids = solids()
    until(lambda: e.rect('bar:area') is not None and (hd(e).get('tips') or [None])[0] is not None)
    bar = e.rect('bar:area')
    h = hd(e)
    box, lo, hi = screen_box(e, ids)
    handles = [p for p in (h.get('tips') or []) if p] + ([h['centre']] if h.get('centre') else [])
    on = [p for p in handles if bar and bar[0] - 4 <= p[0] <= bar[2] + 4 and bar[1] - 4 <= p[1] <= bar[3] + 4]
    check(bar is not None and not crossed(bar, box) and not on, f'{tag}: the bar is shown clear of the selection {[round(x) for x in box]} and its handles: bar {bar}, handles under it {on}')
    print(e.shot(f'{name}_{cam_name}'))
    # the grip on the top: the topmost square on a face of the selection
    grips = {k: v for k, v in e.call(cmd='ui').get('rects', {}).items() if k.startswith('grip:') or k.startswith('stretch:')} or {k: e.rect(k) for k in [f'stretch:{s}' for s in range(6)] + [f'grip:{s}' for s in range(12)] if e.rect(k)}
    top = min(grips.items(), key=lambda kv: kv[1][1] + kv[1][3], default=None)
    check(top is not None and not crossed(bar, top[1]), f'{tag}: the topmost grip is not under the bar: {top} bar {bar}')
    if top is None:
        return
    g = [(top[1][0] + top[1][2]) / 2, (top[1][1] + top[1][3]) / 2]
    u0 = undo_n(e)
    send(e, {'move': [g[0] + 5, g[1] + 3]}, {'move': g}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [g[0], g[1] - 50], 'frames': 12}}, {'wait': 3}, {'release': 'left'}, {'wait': 2})
    until(lambda: undo_n(e) == u0 + 1)
    now = solids() if solids else picked(e) or ids
    lo1 = [min(G.bounds(text(e, i))[0][k] for i in now if text(e, i)) for k in range(3)]
    hi1 = [max(G.bounds(text(e, i))[1][k] for i in now if text(e, i)) for k in range(3)]
    grew = max(abs(a - b) for a, b in zip(lo + hi, lo1 + hi1))
    check(undo_n(e) == u0 + 1 and grew > 8, f'{tag}: that grip pressed and dragged while the bar is shown moves its face, one step: {lo}..{hi} -> {lo1}..{hi1}')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == u0)
    now = solids() if solids else ids
    check(abs(max(G.bounds(text(e, i))[1][2] for i in now) - hi[2]) < 0.01, f'{tag}: Ctrl+Z puts it back')

exe = F.setup()
e = F.Ed(exe, 'free_bar')
try:
    e.new_map('bar', size='small')
    e.call(cmd='brush', op='box', lo=[-64, -64, 0], hi=[64, 64, 128])
    for cam in CAMS:
        case(e, 'block', (0, -64, 64), cam)
    keys(e, 'Delete')
    e.call(cmd='house', op='settings', plinth=False)
    e.call(cmd='house', op='wall', a=[-160, -160], b=[160, -160])
    e.settle(10)
    e.call(cmd='tool', name='select')
    walls = [p for p in e.call(cmd='house', op='info')['parts'] if p['kind'] == 'wall']
    check(len(walls) == 1, f'a wall of a house: {len(walls)}')
    part = lambda: next(p for p in e.call(cmd='house', op='info')['parts'] if p['kind'] == 'wall')
    wall = lambda: part()['solids']
    for cam in CAMS:
        case(e, 'wall', (96, -168, 100), cam, wall)
    e.call(cmd='camera', **CAMS['above'])
    pick(e, (96, -168, 100))
    keys(e, 'Delete')
    until(lambda: not [p for p in e.call(cmd='house', op='info')['parts'] if p['kind'] == 'wall'])
    check(not [p for p in e.call(cmd='house', op='info')['parts'] if p['kind'] == 'wall'], 'the wall taken away')
    e.call(cmd='brush', op='round', shape='pipe', lo=[-128, -128, 0], hi=[128, 128, 128])
    for cam in CAMS:
        case(e, 'pipe', (0, -123, 64), cam)

    # where the bar does not belong
    PIPE = (0, -123, 64)
    e.call(cmd='camera', **CAMS['above'])
    mode = lambda: e.call(cmd='ui').get('work_mode')
    gone = lambda: not F.until(lambda: e.rect('bar:area') is not None, 1.0, 0.05)

    def shown(what):
        ids = pick(e, PIPE)
        until(lambda: e.rect('bar:area') is not None)
        check(ids and e.rect('bar:area') is not None, f'{what}: the pipe picked, its bar shown')
        return ids
    shown('«Всё»')
    send(e, {'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'})
    until(lambda: mode() == 'opt')
    check(mode() == 'opt' and picked(e) and gone(), f'«Оптимизация»: the pipe still picked, no bar over it: mode {mode()}, picked {len(picked(e))}, bar {e.rect("bar:area")}')
    print(e.shot('opt_no_bar'))
    send(e, {'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'})
    until(lambda: mode() == 'all')
    shown('back in «Всё»')
    e.call(cmd='run', name='opt.cordon')
    until(lambda: (e.call(cmd='ui').get('cordon') or {}).get('edit'))
    check((e.call(cmd='ui').get('cordon') or {}).get('edit') and picked(e) and gone(), f'drawing a cordon: no bar over the picked pipe: bar {e.rect("bar:area")}')
    print(e.shot('cordon_no_bar'))
    keys(e, 'Escape')
    until(lambda: not (e.call(cmd='ui').get('cordon') or {}).get('edit'))
    shown('after the cordon')
    e.call(cmd='water', op='draw', on=True)
    until(lambda: (e.call(cmd='water', op='info') or {}).get('drawing'))
    check((e.call(cmd='water', op='info') or {}).get('drawing') and picked(e) and gone(), f'drawing new water: no bar over the picked pipe: bar {e.rect("bar:area")}')
    print(e.shot('water_no_bar'))
    e.call(cmd='water', op='draw', on=False)
    until(lambda: not (e.call(cmd='water', op='info') or {}).get('drawing'))
    shown('after the water')
finally:
    e.stop()
F.finish()
