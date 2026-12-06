"""«Обучение» → «Первые шаги: осмотреться и вещи» by real input, part by part, each part's result asserted on
the map:
1 «Осмотреться» — the view turns and flies (not counted before it does); the lesson is left and picked up again
  from the list («продолжить: часть 1 из 5»); the barrel picked, F flies to it, «Понятно»;
2 «Поставить и подвинуть вещь» — a barrel from the catalogue stands on the ground, dragged ≥ 96 along it, a lamp;
3 «Копия и удаление» — Ctrl+D makes a second barrel there, Delete takes it away again;
4 «Уронить на землю» — the hanging barrel lies on the ground;
5 «Повернуть и набросать» — the crate turns by whole 5° steps, «Назад»/«Показать» on that step, the pile lies on
  the ground round the crate.
Each part starts with its own view, the card heads it «часть N из 5» and says one can stop there.

usage: ux_lesson_basics.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import math, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson
from uxlib import lerp, dist, until

L = Lesson('basics')
e = L.e
L.start()
e.check(L.rects().get('lesson:card') is not None, 'the step card is up')
L.part(0, 1, 5, 'Осмотреться')
e.settle(30)
e.check(L.lesson().get('step') == 0, f'turning is not counted before the view turns ({L.lesson()})')
e.shot('basics_step1')

# ---------------------------------------------------------------- 1 look around
# where a person would grab the map: an open spot, not under the key panel or the card
mid = L.open_spot(dx=260)
for _ in range(4):
    if (L.lesson().get('step') or 0) > 0:
        break
    e.inp({'move': mid}, {'wait': 3}, {'press': 'right'}, {'drag': {'to': [mid[0] + 260, mid[1]], 'frames': 24}}, {'wait': 3}, {'release': 'right'}, frames=10)
    e.settle(10)
L.done(0, 'the view turned with the right button')
e.check(L.lesson().get('step') == 1, f'flying is not counted before the view flies ({L.lesson()})')
c0 = e.call(cmd='camera')
for _ in range(3):
    if (L.lesson().get('step') or 0) > 1:
        break
    e.inp({'move': mid}, {'wait': 3}, {'press': 'right'}, {'key_down': 'w'}, {'sleep': 1200}, {'key_up': 'w'}, {'release': 'right'}, frames=10)
    e.settle(10)
c1 = e.call(cmd='camera')
moved = sum((a - b) ** 2 for a, b in zip(c0['pos'], c1['pos'])) ** 0.5
L.done(1, f'the view flew with W ({moved:.0f} units)')

# leave and come back: the list says which part, picking it goes on at the same step
L.click('lesson:stop', frames=10)
e.settle(20)
e.check(not L.lesson(), '«Закончить» puts the lesson away')
e.check(L.click('top:lessons', frames=10), 'the top bar has «Обучение»')
e.check(L.wait_mark('lesson:picker', tries=20) is not None, '«Обучение» opens the list')
e.shot('basics_resume_picker')
L.click('lesson:pick:basics', frames=10)
L.wait_running()
e.check(L.lesson().get('id') == 'basics' and L.lesson().get('step') == 2 and L.lesson().get('part') == 1, f'the lesson goes on at step 3, part 1 ({L.lesson()})')

g = L.ground(640, 480)
L.aim([640, -200, g + 700], [45, 90])
e.inp({'key': 'Escape'}, frames=4)
L.tap_w([640, 480, g + 22])
L.done(2, 'the barrel is picked')
L.aim([-800, -1600, g + 900], [30, 60])
e.inp({'move': mid}, {'wait': 2}, {'key': 'f'}, frames=10)
end = time.time() + 6
while L.lesson().get('step') == 3 and time.time() < end:
    time.sleep(0.2)
cam = e.call(cmd='camera')
d = sum((a - b) ** 2 for a, b in zip(cam['pos'], [640, 480, g])) ** 0.5
e.check(d <= 600, f'F flew the view to the barrel ({d:.0f} units away)')
L.done(3, 'F flew to the barrel')
e.check(L.wait_mark('lesson:ack', tries=20) is not None, 'the last step of part 1 has «Понятно»')
L.click('lesson:ack', frames=10)
L.done(4, '«Понятно»')

# ---------------------------------------------------------------- 2 put and move a thing
L.part(5, 2, 5, 'Поставить и подвинуть вещь')
e.shot('basics_part2')
g = L.ground(0, 0)
L.aim([0, -900, g + 650], [35, 90])
L.click('group:things')
L.done(5, '«Вещи» open')
L.click('tool:Поставить')
L.done(6, '«Поставить» in hand')
found = False
for word in ('бочка', 'oildrum'):
    e.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': word}, frames=20)
    e.settle(20)
    # a first start builds the catalogue: the panel says so in words, and the word typed finds its models
    # once it is done, without typing it again
    if word == 'бочка' and L.rects().get('browser:collecting'):
        e.shot('basics_collecting')
        e.check(not L.rects().get('model:0'), 'while the catalogue is collected the panel says so instead of a list')
        e.check(until(lambda: not L.rects().get('browser:collecting'), 300), 'the catalogue is collected')
        e.settle(10)
    if L.wait_mark('model:0', tries=6):
        if word != 'бочка':
            L.notes.append('the catalogue finds no barrel by «бочка»; «oildrum» was typed')
        found = True
        break
e.check(found, 'the catalogue finds a barrel')
L.click('model:0')
L.tap_w([-224, 160, g])
L.done(7, 'a barrel on the ground')
b0 = L.things('oildrum|barrel|drum', near=(-224, 160), r=200)
e.check(len(b0) >= 1, f'a barrel stands where the step shows ({len(b0)})')
o0 = b0[0]['origin'] if b0 else [-224, 160, g]
e.check(abs(o0[2] - L.ground(o0[0], o0[1])) < 24, f'on the ground (z {o0[2]:.0f})')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
# Escape changes what floats over the view (the keys panel follows the tool): both ends open again
L.fit([[o0[0], o0[1], o0[2] + 20], [o0[0] + 260, o0[1], o0[2] + 20]])
a = L.px([o0[0], o0[1], o0[2] + 20])
L.tap(a)
L.drag(a, L.px([o0[0] + 260, o0[1], o0[2] + 20]), frames=30)
L.done(8, 'the barrel dragged along the ground')
b1 = [t for t in L.things('oildrum|barrel|drum', near=(o0[0] + 130, o0[1]), r=300) if t['origin'][0] > o0[0] + 90]
o1 = b1[0]['origin'] if b1 else o0
gz = L.ground(o1[0], o1[1])
e.check(b1 and abs(o1[2] - gz) < 24, f'the barrel went {o1[0] - o0[0]:.0f} units and stands on the ground (z {o1[2]:.0f}, ground {gz:.0f})')
e.inp({'key': 'Escape'}, frames=4)
L.click('group:light')
L.click('tool:Поставить')
L.done(9, '«Свет» → «Поставить» in hand')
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
L.done(10, 'a lamp')
lights = [t for t in (e.call(cmd='list', limit=2000) or {}).get('entities', []) if (t.get('class') or t.get('classname') or '') in ('light', 'light_spot')]
e.check(len(lights) >= 1, f'a lamp is on the map ({len(lights)})')
e.shot('basics_part2_done')

# ---------------------------------------------------------------- 3 copy and delete
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.part(11, 3, 5, 'Копия и удаление')
CB = (192, -704)
g = L.ground(*CB)
L.aim([CB[0], CB[1] - 600, g + 420], [35, 90])
e.check(len(L.things('oildrum', near=CB, r=300)) == 1, 'part 3 has its own barrel')
e.shot('basics_part3')
L.tap_w([CB[0], CB[1], g + 24])
L.done(11, 'the barrel picked')
e.inp({'key_down': 'Control'}, {'key': 'd'}, {'key_up': 'Control'}, frames=10)
L.done(12, 'a copy beside it')
e.check(len(L.things('oildrum', near=CB, r=300)) == 2, f'two barrels there after Ctrl+D ({len(L.things("oildrum", near=CB, r=300))})')
e.inp({'key': 'Delete'}, frames=10)
L.done(13, 'the copy deleted')
e.check(len(L.things('oildrum', near=CB, r=300)) == 1, f'one barrel there after Delete ({len(L.things("oildrum", near=CB, r=300))})')

# ---------------------------------------------------------------- 4 drop
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.part(14, 4, 5, 'Уронить на землю')
DB = (1092, -704)
g = L.ground(*DB)
L.aim([DB[0], DB[1] - 600, g + 420], [30, 90])
hang = L.things('oildrum', near=DB, r=100)
z0 = hang[0]['origin'][2] if hang else 0
e.check(z0 > g + 100, f'the barrel of part 4 hangs in the air (z {z0:.0f}, ground {g:.0f})')
e.shot('basics_part4')
L.tap_w([DB[0], DB[1], z0 + 24])
L.done(14, 'the barrel picked')
e.check(L.click('card:Уронить', frames=10), '«Уронить» on the card')
L.done(15, 'the barrel dropped', wait=120)
lay = L.things('oildrum', near=DB, r=150)
z1 = lay[0]['origin'][2] if lay else 999
e.check(abs(z1 - g) < 24, f'the barrel rests on the ground (z {z1:.0f}, ground {g:.0f})')

# ---------------------------------------------------------------- 5 turn and pile
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.part(16, 5, 5, 'Повернуть и набросать')
TC = (-740, -704)
Z = L.ground(*TC)
L.aim([TC[0], TC[1] - 456, Z + 260], [30, 90])


def crates():
    return L.things('wood_crate', near=TC, r=500)


def ang():
    c = crates()
    return c[0].get('angles') if c else None


e.check(len(crates()) == 1, f'one crate in part 5 ({len(crates())})')
L.tap_w([TC[0], TC[1], Z + 20])
L.done(16, 'the crate picked')
if not L.rects().get('tool:Вращать'):
    L.click('group:things', frames=6)
L.click('tool:Вращать')
L.done(17, '«Вращать» in hand')
vr = L.view()
e.inp({'move': [vr[0] + 40, vr[1] + 40]}, frames=4)
h = (e.ui() or {}).get('handles') or {}
pts = h.get('ring') or []
others = (h.get('ring_pitch') or []) + (h.get('ring_roll') or [])


def inside(q):
    return vr[0] + 30 < q[0] < vr[2] - 30 and vr[1] + 30 < q[1] < vr[3] - 30


best = None
for j in range(len(pts) - 1):
    a, b = pts[j], pts[j + 1]
    q = lerp(a, b, 0.5)
    if not (inside(a) and inside(q)) or dist(a, b) < 25:
        continue
    sep = min((dist(a, o) for o in others), default=999)
    if best is None or sep > best[0]:
        best = (sep, a, q)
before = ang()
if e.check(best is not None, 'a point of the flat ring in view, clear of the others'):
    _, a, q = best
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 1}, {'drag': {'to': q, 'frames': 12}}, {'wait': 3}, frames=3)
    e.inp({'release': 'left'}, frames=6)
L.done(18, 'the crate turned')
after = ang()
turned = ((after[1] - before[1]) + 180) % 360 - 180 if before and after else 0
e.check(abs(turned) >= 5 and abs(turned / 5 - round(turned / 5)) < 0.01, f'the yaw turned by whole 5° steps: {before} -> {after}')
L.back_show(18, 'Поворот', test=lambda: abs(((ang() or [0, 0, 0])[1] - before[1] + 180) % 360 - 180) >= 5, what='the turn')
e.inp({'move': [vr[0] + 40, vr[1] + 40]}, frames=4)
# the button lies further down the card: the lesson scrolls the card to it, the check does not
L.click('card:scatter', frames=10)
end = time.time() + 30
while time.time() < end and (e.call(cmd='drop', op='status') or {}).get('active'):
    time.sleep(0.5)
L.done(19, 'a pile of crates')
cs = crates()


def rests(c):
    """On the ground, or on another crate right under it: a pile may stand three high, none hangs in the air."""
    x, y, z = c['origin']
    if -4 < z - L.ground(x, y) < 48:
        return True
    return any(d is not c and math.hypot(d['origin'][0] - x, d['origin'][1] - y) < 48 and 8 < z - d['origin'][2] < 60 for d in cs)


low = [c for c in cs if rests(c)]
tall = max([c['origin'][2] - L.ground(c['origin'][0], c['origin'][1]) for c in cs] or [0])
e.check(len(cs) >= 4 and len(low) == len(cs), f'the copies lie on the ground or on each other round the crate ({len(low)} of {len(cs)}, highest {tall:.0f})')
e.shot('basics_pile')

L.end_card(nxt='home', guide=['tool.select', 'tool.place', 'tool.light', 'tool.rotate'])
L.click('lesson:guide:tool.select', frames=10)
e.check(L.wait_mark('guide:item:tool.select', tries=20) is not None, 'the end card link opens «Справочник» on that card')
e.check(L.rects().get('guide:lesson:tool.select') is not None, 'that card links back to the lesson')
e.inp({'key': 'Escape'}, frames=6)
e.check(L.wait_mark('lesson:next', tries=20) is not None, 'the end card stays after «Справочник»')
L.click('lesson:next', frames=10)
L.wait_running('home')
e.check(L.lesson().get('id') == 'home' and L.lesson().get('step') == 0, f'«Дальше» starts the house lesson ({L.lesson()})')
sys.exit(L.finish())
