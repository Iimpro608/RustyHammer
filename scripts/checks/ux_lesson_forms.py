"""«Обучение» → «Формы блоков, надписи и материал» by real input, part by part, each result asserted:
1 «Труба, купол и срез» — a pipe and a dome from «Блок», the crate's corner cut with «Срезать угол»;
2 «Звезда и надпись» — rays down land on the star inside its box; the wall is flat before the word and something
  stands out of it after, red letters on a grey plate («Назад»/«Показать»); the cut word goes into the wall;
3 «Материал на гранях» — one side picked, it takes the clicked material, «По размеру».

usage: ux_lesson_forms.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
import time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson


def labels(e):
    return [g.get('label') for g in (e.call(cmd='history') or {}).get('undo', [])]


def take_block(L):
    L.take('tool:Блок', 'build')


L = Lesson('forms')
e = L.e
L.start()


def px(*pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def drag(a, b):
    # a large interface leaves a small open view: slide the camera until both ends are in it
    L.fit([a, b])
    p, q = px(a, b)
    e.inp({'move': [p[0] + 6, p[1] + 4]}, {'wait': 3}, {'move': p}, {'wait': 2}, {'press': 'left'},
          {'drag': {'to': [(p[0] + q[0]) / 2, (p[1] + q[1]) / 2], 'frames': 8}}, {'drag': {'to': q, 'frames': 8}}, {'wait': 3}, {'release': 'left'}, frames=10)


# ---------------------------------------------------------------- 1 pipe, dome, bevel
L.part(0, 1, 3, 'Труба, купол и срез')
Z = L.ground(0, 0)
L.aim([100, -1100, Z + 800], [38, 90])
take_block(L)
L.done(0, '«Блок» in hand')
L.click('block:shape:pipe', frames=6)
drag((-128, -128, Z), (128, 128, Z))
L.done(1, 'a pipe')
e.check('Новый блок: труба' in labels(e), 'a pipe in the history')
L.click('block:shape:dome', frames=6)
drag((192, -128, Z), (448, 128, Z))
L.done(2, 'a dome')
e.check('Новый блок: купол' in labels(e), 'a dome in the history')
h = e.call(cmd='raycast', **{'from': [320, 0, Z + 2000], 'dir': [0, 0, -1]}) or {}
e.check(h.get('hit') and h['point'][2] > Z + 32, f'a ray down lands on top of the dome ({h.get("point")})')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
e.call(cmd='tool', name='select')
e.settle(4)
L.fit([[0, -448, Z + 64]])
q = px((0, -448, Z + 64))[0]
L.free(q)
e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': 'left'}, frames=8)
e.settle(6)
L.click('brush:bevel', frames=8)
L.done(3, '«Срезать угол» in hand')
L.fit([[0, -444, Z + 128], [0, -416, Z + 128]])
a, b = px((0, -444, Z + 128), (0, -416, Z + 128))
L.free(a, b)
e.inp({'move': [a[0] + 4, a[1] - 4]}, {'wait': 3}, {'move': a}, {'wait': 6}, frames=6)
e.settle(6)
e.inp({'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, frames=4)
e.settle(6)
e.inp({'release': 'left'}, frames=10)
L.done(4, 'the corner cut')
e.check('Срезать угол' in labels(e), '«Срезать угол» in the history')
h = e.call(cmd='raycast', **{'from': [0, -444, Z + 2000], 'dir': [0, 0, -1]}) or {}
e.check(not h.get('hit') or h['point'][2] < Z + 124, f'the crate\'s top edge is cut away ({h.get("point")})')
e.shot('forms_part1')

# ---------------------------------------------------------------- 2 star and words
OY = 650
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.part(5, 2, 3, 'Звезда и надпись')
Z = L.ground(0, OY)


def top_at(x, y):
    h = e.call(cmd='raycast', **{'from': [x, y, Z + 2000], 'dir': [0, 0, -1]}) or {}
    return h['point'][2] - Z if h.get('hit') else None


def front(x, z):
    h = e.call(cmd='raycast', **{'from': [x, OY - 200, Z + z], 'dir': [0, 1, 0]}) or {}
    return h['point'][1] - OY if h.get('hit') else None


def raised():
    ys = [front(x, z) for x in range(-160, -30, 8) for z in range(72, 124, 6)]
    return min([y for y in ys if y is not None] or [999]) < 158


def panel(m, frames=6):
    L.reach(m, area='block:panel')
    # the panel may still be gliding to it: a person clicks once it has stopped
    last, end = None, time.time() + 3
    while time.time() < end:
        r = L.rects().get(m)
        if r and r == last:
            break
        last = r
        e.settle(3)
    L.click(m, frames=frames)


L.aim([-200, OY - 1150, Z + 700], [40, 90])
take_block(L)
L.done(5, '«Блок» in hand')
L.click('block:shape:figure', frames=6)
L.click('block:fig:star', frames=6)
a, b = L.px([-448, OY - 416, Z]), L.px([-192, OY - 160, Z])
e.inp({'move': [a[0] + 5, a[1] + 3]}, {'wait': 3}, {'move': a}, {'sleep': 200}, {'press': 'left'}, {'drag': {'to': [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], 'frames': 8}}, {'drag': {'to': b, 'frames': 8}}, {'sleep': 300}, {'release': 'left'}, frames=10)
L.done(6, 'a star in the box')
e.settle(10)
tops = {(x, y): top_at(x, OY + y) for x in range(-416, -191, 32) for y in range(-384, -159, 32)}
hit = [k for k, t in tops.items() if t is not None and t > 16]
if not e.check(len(hit) >= 6, f'rays down inside the box land on the star ({len(hit)} of {len(tops)})'):
    e.shot('forms_star')
    print('star drawn from', a, 'to', b, 'camera', e.call(cmd='camera'), 'brush', (e.call(cmd='brush', op='info') or {}).get('bounds'), flush=True)
panel('block:shape:text', frames=6)
panel('block:text_mode:raised', frames=4)
panel('block:text_mat:cvet_krasnyi', frames=4)
panel('block:text_back:cvet_seryi', frames=4)
tt = (e.ui() or {}).get('text') or {}
e.check('krasn' in str(tt.get('mat')) and 'sery' in str(tt.get('back')), f'the tool holds red letters on a grey plate ({tt.get("mat")}, {tt.get("back")})')
L.done(7, 'red letters on a grey plate chosen')
L.aim([64, OY - 560, Z + 220], [10, 90])
e.check(not raised(), 'the wall is flat before the word')
L.fit([[-96, OY + 160, Z + 96]])
p = L.px([-96, OY + 160, Z + 96])
L.free(p)
e.inp({'move': [p[0] + 5, p[1] + 3]}, {'wait': 3}, {'move': p}, {'sleep': 500}, {'click': 'left'}, frames=10)
L.done(8, 'the raised word on the wall')
e.check(raised(), 'something stands out of the wall where the word went')
txt = ((e.ui() or {}).get('brush_card') or {}).get('text') or {}
e.check('krasn' in str(txt.get('mat')) and 'sery' in str(txt.get('back')), f'red letters on a grey plate ({txt.get("mat")}, {txt.get("back")})')
L.back_show(8, 'Надпись «*»', test=raised, what='the raised word')
panel('block:text_mode:cut', frames=6)
L.fit([[192, OY + 160, Z + 96]])
p = L.px([192, OY + 160, Z + 96])
L.free(p)
e.inp({'move': [p[0] + 5, p[1] + 3]}, {'wait': 3}, {'move': p}, {'sleep': 500}, {'click': 'left'}, frames=10)
if not L.wait_step(lambda ls: (ls.get('step') or 0) > 9, 6):
    e.shot('forms_cut_hover')
    print('cut word hover:', (e.ui() or {}).get('text'), 'camera', e.call(cmd='camera'), flush=True)
if not L.done(9, 'the cut word in the wall'):
    cam = e.call(cmd='camera') or {}
    c = cam.get('pos') or [0, 0, 0]
    to = [192, OY + 160, Z + 96]
    d = [to[i] - c[i] for i in range(3)]
    n = sum(x * x for x in d) ** 0.5 or 1
    print('cut word missed: aimed', [round(x) for x in p], 'camera', cam, 'sight to the spot', e.call(cmd='raycast', **{'from': c, 'dir': [x / n for x in d]}), flush=True)
deep = [front(x, z) for x in range(120, 270, 6) for z in range(72, 124, 6)]
e.check(max([y for y in deep if y is not None] or [0]) > 161, 'somewhere in the word a ray goes into the wall past its face')
e.shot('forms_words')

# ---------------------------------------------------------------- 3 faces
OX = 1000
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.part(10, 3, 3, 'Материал на гранях')
Z = L.ground(OX, 0)
L.aim([OX, -520, Z + 140], [8, 90])
L.click('group:build')
if not L.wait_mark('tool:Грани', tries=5) and L.rects().get('group:more:build'):
    L.click('group:more:build', frames=6)
L.click('tool:Грани')
L.done(10, '«Грани» in hand')
L.tap_w([OX - 128, -12, Z + 90])
L.done(11, 'a side of the wall picked')
f = e.call(cmd='face', op='info') or {}
e.check((f.get('selected') or 0) >= 1, f'a side is picked ({f.get("selected")})')
m0 = f.get('material')
L.click('face:browse', frames=10)
e.settle(20)
L.wait_mark('mat:search', tries=30)
tiles = sorted((r[1], r[0], k) for k, r in L.rects().items() if k.startswith('mat:') and '/' in k[4:] and k[4:].lower() != (m0 or '').lower())
e.check(bool(tiles), 'the catalogue shows materials')
if tiles:
    L.click(tiles[0][2], frames=10)
L.done(12, 'a new material')
f = e.call(cmd='face', op='info') or {}
e.check(f.get('material') and f.get('material') != m0, f'the side has the clicked material ({m0} → {f.get("material")})')
e.inp({'key': 'Escape'}, frames=6)
L.click('face:По размеру', frames=10)
L.done(13, 'fitted to the side')
e.shot('forms_faces')
L.end_card(nxt='land', guide=['tool.block', 'tool.bevel', 'tool.faces'])
sys.exit(L.finish())
