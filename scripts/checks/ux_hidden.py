"""Hidden things cannot get lost: the plate after a hide, the «Скрыто» chip and its list, Ctrl+Z / Ctrl+Y,
outlines, building parts and switched-off layers, all through real input (QA 30, owner's report).

usage: ux_hidden.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre

e = Ed()
e.wait_loaded()
CAM = dict(pos=[-13350, -420, 260], ang=[25, 45])


def vp(fx, fy):
    v = e.ui().get('view_rect') or [78, 38, 1228, 874]
    return [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]


def hidden():
    return e.call(cmd='layers').get('hidden', 0)


def ctrl(k):
    e.inp({'move': vp(0.5, 0.02)}, {'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=6)
    e.settle(4)


def fresh(simple):
    e.reset_input()
    e.call(cmd='settings', set={'simple': simple})
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    if hidden():
        e.call(cmd='show')
    e.call(cmd='layers', show=['trees', 'plants', 'rocks', 'buildings', 'furniture', 'lights', 'other', 'brushes', 'water'])
    e.call(cmd='select', clear=True)
    e.call(cmd='brush', op='clear')
    e.call(cmd='tool', name='select')
    e.call(cmd='camera', **CAM)
    e.settle(4)


def find_prop():
    for fy in (0.55, 0.65, 0.45, 0.75, 0.35):
        for fx in (0.6, 0.75, 0.85, 0.4, 0.3, 0.2):
            p = vp(fx, fy)
            e.inp({'move': p}, frames=4)
            for i in e.ui().get('hover_ids') or []:
                ent = e.ent(i)
                if ent and ent.get('class', '').startswith('prop_'):
                    return p
    return None


# ---------------------------------------------------------------- a thing hidden in the simple layout
fresh(False)
p = find_prop()
e.check(p is not None, 'a prop under the cursor to hide')
if p:
    e.call(cmd='settings', set={'simple': True})
    e.settle(3)
    e.click(p)
    e.inp({'move': p}, {'key': 'h'}, frames=6)
    e.check(hidden() == 1, 'H hides the selected thing')
    e.check(e.mark('hidden:plate') is not None and e.mark('hidden:plate:back') is not None, 'right after hiding a plate names it and offers «Вернуть»')
    e.check(e.mark('hidden:chip') is not None, 'the «Скрыто» chip is on the view')
    e.shot('30_simple_after_hide')

    ctrl('z')
    e.check(hidden() == 0 and e.mark('hidden:chip') is None, 'Ctrl+Z shows it again and the chip goes')
    ctrl('y')
    e.check(hidden() == 1, 'Ctrl+Y hides it again')

    e.inp({'click_at': centre(e.mark('hidden:count'))}, frames=6)
    rows = [k for k in e.ui().get('rects', {}) if k.startswith('hidden:row:show:')]
    e.check(len(rows) == 1, f'the count opens the list with a row for it ({rows})')
    # a picture of the thing: a plain icon first, the catalogue thumbnail once it is drawn
    seq = rows[0].rsplit(':', 1)[1] if rows else None
    pic = None
    for _ in range(40):
        r = e.ui().get('rects', {})
        pic = 'thumb' if f'hidden:thumb:{seq}' in r else 'icon' if f'hidden:icon:{seq}' in r else None
        if pic == 'thumb':
            break
        e.settle(10)
    e.check(pic == 'thumb', f'the row gets a picture of the thing ({pic})')
    e.shot('30_list')
    fly = [k for k in e.ui().get('rects', {}) if k.startswith('hidden:row:fly:')]
    if fly:
        cam0 = e.call(cmd='camera')
        e.inp({'click_at': centre(e.mark(fly[0]))}, frames=8)
        e.settle(6)
        e.check(e.call(cmd='camera') != cam0, '«перелететь» moves the camera to it')
    if rows:
        e.inp({'click_at': centre(e.mark(rows[0]))}, frames=6)
        e.check(hidden() == 0, '«показать» in the row brings it back')

    # the plate's own button
    e.call(cmd='camera', **CAM)
    e.settle(3)
    e.click(p)
    e.inp({'move': p}, {'key': 'h'}, frames=6)
    b = e.mark('hidden:plate:back')
    if b:
        e.inp({'click_at': centre(b)}, frames=6)
        e.check(hidden() == 0, '«Вернуть» on the plate brings it back')

    # outlines
    e.click(p)
    e.inp({'move': p}, {'key': 'h'}, frames=6)
    g = e.mark('hidden:ghost')
    e.check(g is not None, 'the chip offers outlines («призраком»)')
    if g:
        e.inp({'click_at': centre(g)}, frames=6)
        e.shot('30_ghost')
        e.inp({'click_at': centre(e.mark('hidden:ghost'))}, frames=4)
    s = e.mark('hidden:show')
    if s:
        e.inp({'click_at': centre(s)}, frames=6)
        e.check(hidden() == 0 and e.mark('hidden:chip') is None, '«Показать всё» brings everything back')

# ---------------------------------------------------------------- a building
fresh(False)
e.click(vp(0.5, 0.45))
e.settle(4)
e.inp({'move': vp(0.5, 0.45)}, {'key': 'h'}, frames=8)
c = e.mark('hidden:chip')
e.check(c is not None, 'a hidden building shows in the chip')
e.shot('30_building')
if c:
    ctrl('z')
    e.check(e.mark('hidden:chip') is None, 'Ctrl+Z shows the building again')

# ---------------------------------------------------------------- a switched-off layer
fresh(False)
e.call(cmd='layers', hide=['trees'])
e.settle(4)
c = e.mark('hidden:chip')
e.check(c is not None, 'a switched-off layer shows in the chip')
if c:
    e.inp({'click_at': centre(e.mark('hidden:count'))}, frames=6)
    e.check(e.mark('hidden:layer:trees') is not None, 'the list has the layer with «включить»')
    e.shot('30_layer')
    e.inp({'click_at': centre(e.mark('hidden:show'))}, frames=6)
    e.check(e.mark('hidden:chip') is None, '«Показать всё» turns the layer back on')
e.call(cmd='settings', set={'simple': False})
# layers are kept with the map's project: leave every one on for the next check
e.call(cmd='layers', show=['trees', 'plants', 'rocks', 'buildings', 'furniture', 'lights', 'other', 'brushes', 'water'])

sys.exit(1 if e.done() else 0)
