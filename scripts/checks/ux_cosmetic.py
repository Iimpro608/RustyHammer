"""Wording and drawing through real input (QA 43-47).

usage: ux_cosmetic.py   (env WF_PORT, WF_SHOTS, WF_TAG)
Most of these are judged on the window shots; the checks catch what the `ui` report can see.
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre

e = Ed()
e.wait_loaded()
CAM = dict(pos=[-13350, -420, 260], ang=[25, 45])


def view():
    return e.ui().get('view_rect') or [78, 38, 1228, 874]


def vp(fx, fy):
    v = view()
    return [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]


def fresh():
    e.reset_input()
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    e.call(cmd='select', clear=True)
    e.call(cmd='brush', op='clear')
    e.call(cmd='tool', name='select')
    e.call(cmd='camera', **CAM)
    e.inp({'move': vp(0.5, 0.02)}, frames=4)


def find_prop():
    for fy in (0.55, 0.65, 0.45, 0.75, 0.35):
        for fx in (0.6, 0.75, 0.85, 0.4, 0.3, 0.5, 0.2):
            p = vp(fx, fy)
            e.inp({'move': p}, frames=4)
            for i in e.ui().get('hover_ids') or []:
                ent = e.ent(i)
                if ent and ent.get('class', '').startswith('prop_'):
                    return p, i
    return None, None


# ---------------------------------------------------------------- 43: menu rows do not run under their keys
fresh()
p, pid = find_prop()
e.check(pid is not None, '43 a prop under the pointer')
if pid:
    e.click(p)
    e.rclick(p)
    r = e.mark('ctx:Только выбранное (спрятать остальное)')
    e.check(r is not None, '43 «Только выбранное» in the thing menu')
    if r:
        z = e.ui().get('zoom') or 1.0
        e.check(r[2] - r[0] > 300 * z, f'43 the row grew wider than the plain menu width for its keys ({r[2] - r[0]:.0f} px)')
    e.shot('43_thing_menu')
    e.inp({'key': 'Escape'}, frames=3)

fresh()
g = vp(0.5, 0.9)
e.rclick(g)
pl, paste = e.mark('ctx:Поставить сюда…'), e.mark('ctx:Вставить сюда')
e.check(pl is not None and paste is not None, '43 ground menu rows found')
if pl and paste:
    e.check(abs(pl[0] - paste[0]) < 2 and abs((pl[2] - pl[0]) - (paste[2] - paste[0])) < 3, f'43 «Поставить сюда…» lines up with the rows under it ({pl} / {paste})')
e.shot('43_ground_menu')
e.inp({'key': 'Escape'}, frames=3)

# ---------------------------------------------------------------- 44: the ruler prints round numbers
fresh()
e.call(cmd='tool', name='measure')
e.settle(3)
e.click(vp(0.4, 0.8))
e.click(vp(0.62, 0.7))
e.shot('44_measure')
e.inp({'key': 'Escape'}, frames=3)

# ---------------------------------------------------------------- 45, 46: catalogue counts and tile captions
fresh()
e.call(cmd='ui', panel='browser', source='catalog', search='бочка')
e.settle(6)
time.sleep(1.5)
e.settle(3)
e.shot('45_46_catalogue')
v = view()
tile = [v[2] + 62, 260 * (v[3] / 874)]
e.inp({'move': tile}, {'wait': 40}, frames=4)
time.sleep(0.8)
e.settle(3)
e.shot('46_tile_hover')
e.call(cmd='ui', panel='browser', source='catalog', search='')
e.settle(3)

# ---------------------------------------------------------------- 47: layers menu stays open; light tool over a card
fresh()
r = e.mark('menu:Слои')
e.inp({'click_at': centre(r)}, frames=5)
rows = [k for k in e.ui().get('rects', {}) if k.startswith('layer:')]
e.check(len(rows) >= 2, f'47 layer rows in the menu ({len(rows)})')
if len(rows) >= 2:
    a = e.mark(rows[0])
    e.inp({'click_at': centre(a)}, frames=5)
    e.check(bool(e.ui().get('popup_open')), '47 the Слои menu stays open after ticking a layer')
    b = e.mark(rows[0])
    if b:
        e.inp({'click_at': centre(b)}, frames=5)
    e.shot('47_layers')
e.inp({'key': 'Escape'}, frames=3)

fresh()
p, pid = find_prop()
if pid:
    e.click(p)
    e.inp({'move': vp(0.5, 0.02)}, frames=3)
    e.shot('47_card_thumb')
    e.inp({'key': 'l'}, frames=5)
    u = e.ui()
    e.check(u['tool'] == 'Light', f'47 L picks the light tool ({u["tool"]})')
    e.shot('47_light_over_card')
    e.inp({'key': 'Escape'}, frames=3)

sys.exit(1 if e.done() else 0)
