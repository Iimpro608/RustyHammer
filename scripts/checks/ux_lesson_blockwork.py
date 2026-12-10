"""«Обучение» → «Блоки: поставить, разрезать, прорезать» by real input, part by part, each result asserted:
1 «Блок и разрез» — a block from a drag; «Резать» across it and Enter: one «Разрезать блок»;
2 «Проём и клин» — «Проём…» on the left piece cuts a hole through it; a wedge; the steps for tools this build
  does not have are left out;
3 «Дверь, окно и люк в блоке» — level rays pass through the door and window (not under the window), a ray down
  passes the hatch in the slab; «Назад»/«Показать» on the window;
4 «Блок по точкам и отверстие» — a ray down inside the four corners lands on the new block and not outside the
  slanted side («Назад»/«Показать»); nothing cut before «Вырезать отверстие», a ray through the ring after.

usage: ux_lesson_blockwork.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson


def undo_labels(e):
    return [g.get('label') for g in (e.call(cmd='history') or {}).get('undo', [])]


def take(L, name):
    # a pointed tool opens «Остальные» by itself; «Остальные» is clicked only when the tool is still not there
    L.take(name, 'build')


L = Lesson('blockwork')
e = L.e
L.start()

# ---------------------------------------------------------------- 1 block and cut
L.part(0, 1, 4, 'Блок и разрез')
Z = L.ground(0, 0)
L.aim([0, -700, Z + 900], [55, 90])
L.click('group:build')
L.done(0, '«Строить» open')
take(L, 'tool:Блок')
L.done(1, '«Блок» in hand')
L.drag_w([-256, -32, Z], [256, 32, Z])
L.done(2, 'a block')
b = (e.call(cmd='brush', op='info') or {}).get('bounds')
hi = b[1] if isinstance(b, list) and len(b) == 2 else (b or {}).get('max') if isinstance(b, dict) else None
lo = b[0] if isinstance(b, list) and len(b) == 2 else (b or {}).get('min') if isinstance(b, dict) else None
top = (hi or [0, 0, Z + 128])[2]
e.check(hi is not None and hi[2] - Z > 32, f'the block stands up from the ground ({b})')
take(L, 'tool:Резать')
L.done(3, '«Резать» in hand')
y0, y1 = ((lo or [0, -64])[1] + 16, (hi or [0, 64])[1] - 16)
L.drag_w([64, y0, top], [64, y1, top], frames=14)
e.inp({'key': 'Enter'}, frames=8)
L.done(4, 'the block cut in two')
e.check(undo_labels(e).count('Разрезать блок') == 1, 'one step «Разрезать блок» in the history')
e.shot('blockwork_cut')

# ---------------------------------------------------------------- 2 hole and wedge
L.part(5, 2, 4, 'Проём и клин')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.aim([0, -700, Z + 900], [55, 90])
L.tap_w([-120, 0, top])
e.settle(10)
if L.wait_mark('brush:cut', tries=10):
    L.click('brush:cut', frames=8)
else:
    L.click('bar:cut', frames=8)
L.done(5, '«Проём…» open on the piece')
L.aim([-120, -600, Z + 90], [5, 90])
L.drag_w([-200, -32, Z + 40], [-80, -32, Z + 140], frames=16)
# the frame waits on the wall until «Вырезать» beside it
L.click('cut:bar:go', frames=10)
L.done(6, 'a hole through the piece')
h = e.call(cmd='raycast', **{'from': [-140, -300, Z + 90], 'dir': [0, 1, 0]}) or {}
e.check(not h.get('hit') or h['point'][1] > 40, f'a level ray passes through the hole in the piece ({h.get("point")})')
e.check(L.lesson().get('step') != 7, f'the points-tool step is left out in this build ({L.lesson()})')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.aim([0, -700, Z + 900], [55, 90])
take(L, 'tool:Блок')
L.click('block:shape:wedge', frames=6)
L.drag_w([-128, -384, Z], [128, -128, Z])
L.done(10, 'a wedge')
e.check('Новый блок: клин' in undo_labels(e), 'a step «Новый блок: клин» in the history')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
e.shot('blockwork_wedge')

# ---------------------------------------------------------------- 3 openings in any block
OY = 800
L.part(11, 3, 4, 'Дверь, окно и люк в блоке')
Z = L.ground(0, OY)
L.aim([96, OY - 640, Z + 260], [18, 90])


def through(x, z, y0=OY - 300):
    h = e.call(cmd='raycast', **{'from': [x, y0, Z + z], 'dir': [0, 1, 0]}) or {}
    return not h.get('hit') or h['point'][1] > OY + 20


def down_through(x, y):
    h = e.call(cmd='raycast', **{'from': [x, y, Z + 300], 'dir': [0, 0, -1]}) or {}
    return h.get('hit') and h['point'][2] < Z + 20


e.check(not through(-96, 56) and not through(96, 72) and not down_through(136, OY - 140), 'the blocks of part 3 stand whole')
if not L.rects().get('tool:Проём'):
    L.click('group:build', frames=6)
L.click('tool:Проём')
L.done(11, '«Проём» in hand')


def poke(x, y, z):
    L.fit([[x, y, Z + z]])
    p = L.px([x, y, Z + z])
    L.free(p)
    e.inp({'move': [p[0] + 6, p[1] + 4]}, {'wait': 3}, {'move': p}, {'sleep': 400}, {'click': 'left'}, frames=10)


L.click('build:op:door', frames=6)
poke(-96, OY - 16, 56)
L.done(12, 'a door through the block')
e.check(through(-96, 56), 'a ray through the door passes the block')
L.click('build:op:window', frames=6)
poke(96, OY - 16, 72)
L.done(13, 'a window through the block')
e.check(through(96, 72), 'a ray through the window passes the block')
# from between the slab and the block: low down the slab would stop the ray on its own
e.check(not through(96, 20, OY - 24), 'under the window the block is still whole')
L.back_show(13, 'Окно в блоке', test=lambda: through(96, 72), what='the window')
L.click('build:op:door', frames=6)
poke(136, OY - 140, 24)
L.done(14, 'a hatch through the slab')
e.check(down_through(136, OY - 140), 'a ray down through the hatch reaches the ground under the slab')
e.shot('blockwork_openings')

# ---------------------------------------------------------------- 4 outline block and hole
OX, OY = 1000, -100
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.part(15, 4, 4, 'Блок по точкам и отверстие')
Z = L.ground(OX, OY)
CORNERS = [(-192, -320), (128, -352), (224, -96), (-96, -64)]


def block_at(x, y):
    h = e.call(cmd='raycast', **{'from': [OX + x, OY + y, Z + 2000], 'dir': [0, 0, -1]}) or {}
    return bool(h.get('hit')) and h['point'][2] > Z + 8


def wall_open():
    h = e.call(cmd='raycast', **{'from': [OX, OY + 40, Z + 80], 'dir': [0, 1, 0]}) or {}
    return not h.get('hit') or h['point'][1] > OY + 200


L.aim([OX, OY - 900, Z + 700], [40, 90])
take(L, 'tool:Блок')
L.done(15, '«Блок» in hand')
L.click('block:shape:outline', frames=6)
L.fit([[OX + c[0], OY + c[1], Z] for c in CORNERS])
for c in CORNERS:
    p = L.px([OX + c[0], OY + c[1], Z])
    L.free(p)
    e.inp({'move': [p[0] + 5, p[1] + 3]}, {'wait': 2}, {'move': p}, {'sleep': 150}, {'click': 'left'}, {'sleep': 300}, frames=4)
e.inp({'key': 'Enter'}, frames=10)
L.done(16, 'a block by the four corners')
e.check(block_at(16, -200), 'a ray down inside the outline lands on the new block')
e.check(not block_at(-180, -90), 'outside the slanted side there is no block')
L.back_show(16, 'Новый блок: по точкам', test=lambda: block_at(16, -200), what='the outline block')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
take(L, 'tool:Отверстие')
L.done(17, '«Отверстие» in hand')
L.aim([OX, OY, Z + 140], [20, 90])
L.click('hole:through', frames=6)
L.fit([[OX, OY + 160, Z + 80], [OX + 40, OY + 160, Z + 80]])
a, b = L.px([OX, OY + 160, Z + 80]), L.px([OX + 40, OY + 160, Z + 80])
L.free(a, b)
e.inp({'move': [a[0] + 5, a[1] + 3]}, {'wait': 3}, {'move': a}, {'sleep': 300}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, {'release': 'left'}, frames=10)
L.done(18, 'the hole drawn on the wall')
e.check(not wall_open(), 'nothing is cut before «Вырезать отверстие»')
L.click('hole:go', frames=10)
L.done(19, 'the hole cut')
e.check(wall_open(), 'a ray through the ring passes the wall')
e.shot('blockwork_hole')
L.end_card(nxt='forms', guide=['tool.block', 'tool.clip', 'build.opening', 'tool.hole'])
sys.exit(L.finish())
