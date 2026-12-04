"""«Обучение» → «Поставить и подвинуть вещь» by real input: «Вещи» → «Поставить», the barrel found in the
catalogue by the word the card gives and clicked onto the ground, then dragged along the ground, then a lamp
from «Свет». Asserts the result: the barrel stands on the ground where it was dragged to, the lamp is there,
and the end card offers lesson 3. On a first start, while the catalogue is still collected, the panel says so
instead of an empty list, and the word typed finds the barrel once it is done without being typed again.

usage: ux_lesson_place.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson
from uxlib import until


def barrels(e):
    st = e.call(cmd='list', limit=500) or {}
    return [t for t in st.get('entities', st.get('items', [])) if any(w in (t.get('model') or '').lower() for w in ('oildrum', 'barrel', 'drum'))]


L = Lesson('place')
e = L.e
L.start()
g = L.ground(0, 0)
L.aim([0, -900, g + 650], [35, 90])

L.click('group:things')
L.done(0, '«Вещи» open')
L.click('tool:Поставить')
L.done(1, '«Поставить» in hand')
found = False
for word in ('бочка', 'oildrum'):
    e.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': word}, frames=20)
    e.settle(20)
    # a first start builds the catalogue: the panel says so in words, and the word typed finds its models
    # once it is done, without typing it again
    if word == 'бочка' and L.rects().get('browser:collecting'):
        e.shot('place_collecting')
        e.check(not L.rects().get('model:0'), 'while the catalogue is collected the panel says so instead of a list')
        e.check(until(lambda: not L.rects().get('browser:collecting'), 300),'the catalogue is collected')
        e.settle(10)
    if L.wait_mark('model:0', tries=6):
        if word != 'бочка':
            L.notes.append('the catalogue finds no barrel by «бочка»; «oildrum» was typed')
        found = True
        break
e.check(found, 'the catalogue finds a barrel')
e.shot('place_search')
L.click('model:0')
# a new map's spawn point stands at 0, 0: the barrel goes beside it
L.tap(L.px([-224, 160, g]))
L.done(2, 'a barrel on the ground')
b0 = barrels(e)
e.check(len(b0) >= 1, f'a barrel is on the map ({len(b0)})')
o0 = b0[0]['origin'] if b0 else [0, 0, g]

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
a = L.px([o0[0], o0[1], o0[2] + 20])
L.tap(a)
b = L.px([o0[0] + 260, o0[1], o0[2] + 20])
L.drag(a, b, frames=30)
L.done(3, 'the barrel dragged along the ground')
b1 = barrels(e)
o1 = b1[0]['origin'] if b1 else o0
far = ((o1[0] - o0[0]) ** 2 + (o1[1] - o0[1]) ** 2) ** 0.5
gz = L.ground(o1[0], o1[1])
e.check(far >= 96 and abs(o1[2] - gz) < 24, f'the barrel went {far:.0f} units and stands on the ground (z {o1[2]:.0f}, ground {gz:.0f})')
e.shot('place_moved')

e.inp({'key': 'Escape'}, frames=4)
L.click('group:light')
L.click('tool:Поставить')
L.done(4, '«Свет» → «Поставить» in hand')
# the light tool's strip of options lies over the view: a spot by the barrel it covers is passed over
vr = e.ui()['view_rect']
spot = None
for dx, dy in ((120, 100), (120, -100), (-120, -100), (-120, 100), (200, 0), (-200, 0)):
    p = L.px([o1[0] + dx, o1[1] + dy, gz])
    if not (vr[0] + 20 < p[0] < vr[2] - 20 and vr[1] + 20 < p[1] < vr[3] - 20):
        continue
    e.inp({'move': p}, {'wait': 3}, frames=3)
    if not e.ui().get('over_ui'):
        spot = p
        break
e.check(spot is not None, f'a free spot on the ground by the barrel for the lamp ({spot})')
L.tap(spot or L.px([o1[0] + 120, o1[1] + 100, gz]))
L.done(5, 'a lamp')
st = e.call(cmd='list', limit=500) or {}
# the new map's sun is a light_environment: only a placed lamp counts
lights = [t for t in st.get('entities', st.get('items', [])) if (t.get('class') or t.get('classname') or '') in ('light', 'light_spot')]
e.check(len(lights) >= 1, f'a lamp is on the map ({len(lights)})')
e.shot('place_lamp')
L.end_card(nxt='copy', guide=['tool.place', 'tool.light'])
sys.exit(L.finish())
