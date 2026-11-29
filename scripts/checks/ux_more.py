"""Hidden things, filters, card buttons, eraser, figures and the 2D view through real input
(QA 28, 30, 40, 41).

usage: ux_more.py   (env WF_PORT, WF_SHOTS, WF_TAG)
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


e.call(cmd='settings', set={'simple': False})

# ---------------------------------------------------------------- 41: card buttons say what they do
fresh()
p, pid = find_prop()
if pid:
    e.click(p)
    e.call(cmd='ui', panel='props')
    e.settle(4)
    names = [k for k in e.ui().get('rects', {}) if k.startswith('card:')]
    e.check(len(names) >= 10, f'41 the card buttons carry words ({len(names)}: {names[:6]})')
    rects = e.ui().get('rects', {})
    right = max((rects[k][2] for k in names), default=0)
    edge = 1600 - 8 * e.ui().get('zoom', 1.0)
    e.check(0 < right <= edge, f'41 the worded buttons wrap inside the panel (right {right:.0f}, edge {edge:.0f})')
    e.shot('41_card_buttons')

# ---------------------------------------------------------------- 30: hidden things leave a chip
    e.inp({'move': p}, {'key': 'h'}, frames=6)
    chip = e.mark('hidden:show')
    e.check(chip is not None, '30 after H a «Скрыто … — показать» chip is on the view')
    e.shot('30_hidden_chip')
    if chip:
        e.inp({'click_at': centre(chip)}, frames=6)
        e.check(e.mark('hidden:show') is None and not e.ent(pid).get('hidden'), '30 the chip brings the hidden thing back')

# ---------------------------------------------------------------- 28: the filter block folds while filters are on
fresh()
e.call(cmd='ui', panel='browser', source='catalog', filters=['mat_wood'], show_filters=True)
e.settle(5)
t = e.mark('filter:toggle')
e.check(t is not None, '28 the filter switch is there')
if t:
    e.inp({'click_at': centre(t)}, frames=5)
    off = e.mark('filter:off:mat_wood')
    e.check(off is not None, '28 folded, the active filter stays in view as a chip')
    e.shot('28_filters_folded')
    e.call(cmd='settings', set={'simple': True})
    e.settle(5)
    off = e.mark('filter:off:mat_wood')
    e.check(off is not None, '28 the simple layout still shows the filter in force')
    e.shot('28_filters_simple')
    if off:
        e.inp({'click_at': centre(off)}, frames=5)
        e.check(e.mark('filter:off:mat_wood') is None, '28 a click on the chip drops that filter')
    e.call(cmd='settings', set={'simple': False})
    e.settle(3)

# ---------------------------------------------------------------- 40: eraser says when it found nothing; figures go away
fresh()
e.call(cmd='tool', name='erase')
e.settle(3)
# the second stroke on the same spot finds nothing left, whatever stood there
spot = vp(0.5, 0.9)
e.click(spot)
e.settle(4)
h0 = e.call(cmd='history').get('undo') or []
e.inp({'move': vp(0.5, 0.02)}, {'wait': 2}, frames=2)
e.click(spot)
time.sleep(0.2)
e.settle(4)
msg = e.ui().get('toast') or ''
e.shot('40_erase_nothing')
if h0 and str(h0[-1]).find('Стереть') >= 0:
    e.call(cmd='undo')
e.check('нет вещей' in msg, f'40 an eraser click that removed nothing says so ({msg!r})')
e.inp({'key': 'Escape'}, frames=3)

fresh()
e.call(cmd='tool', name='figure')
e.settle(3)
e.click(vp(0.45, 0.85))
e.settle(3)
c = e.mark('figure:clear')
e.check(c is not None, '40 a placed figure can be removed («Убрать все фигуры»)')
if c:
    e.inp({'click_at': centre(c)}, frames=5)
    e.check(e.mark('figure:clear') is None, '40 the figures are gone')
e.inp({'key': 'Escape'}, frames=3)

# ---------------------------------------------------------------- 40: 2D wheel zoom
fresh()
e.call(cmd='ui', views=['top'])
e.settle(6)
r = e.mark('ortho:top')
if r:
    s0 = next(v['scale'] for v in e.ui()['views'] if v['view'] == 'top')
    e.inp({'move': centre(r)}, {'wait': 2}, {'wheel': 3}, {'wait': 20}, frames=4)
    s1 = next(v['scale'] for v in e.ui()['views'] if v['view'] == 'top')
    e.check(s1 / s0 > 1.6, f'40 three wheel notches zoom the 2D view in noticeably (x{s1 / s0:.2f})')
    e.shot('40_2d_zoom')
e.call(cmd='ui', views=[])

# ---------------------------------------------------------------- 27: the simple layout has favourites, recent, the map list and layers
fresh()
e.call(cmd='settings', set={'simple': True})
e.call(cmd='ui', panel='browser')
e.settle(5)
fav = e.mark('quick:fav')
e.check(fav is not None and e.mark('quick:recent') is not None, '27 «Избранное» and «Недавние» in the simple layout')
if fav:
    e.inp({'click_at': centre(fav)}, frames=4)
    e.shot('27_simple_favourites')
    e.inp({'click_at': centre(fav)}, frames=4)
lay = e.mark('menu:Слои')
e.check(lay is not None, '27 «Слои» in the simple top bar')
if lay:
    e.inp({'click_at': centre(lay)}, frames=5)
    e.check(e.ui().get('popup_open'), '27 the layers menu opens')
    e.shot('27_simple_layers')
    e.inp({'key': 'Escape'}, frames=3)
e.call(cmd='ui', source='map')
e.settle(5)
src = e.ui().get('source')
e.shot('27_simple_on_map')
e.check(src == 'map', f'27 the simple layout keeps «На карте» ({src})')
e.call(cmd='ui', source='catalog')
e.call(cmd='settings', set={'simple': False})

sys.exit(1 if e.done() else 0)
