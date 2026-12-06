"""«Обучение» → «Карта: история, клавиши, области и игра» by real input, part by part, each result asserted:
1 «История одной вещи» — the crate and the drum dragged; «Назад»/«Показать» on the drum; «Вернуть к этому виду»
  puts only the crate back where the lesson put it, in one undo step;
2 «Свои клавиши» — the key sheet opens and closes, «Копия рядом» goes from Ctrl+D to Ctrl+J and back, no own key
  left;
3 «Области сборки» — the part switches to «Оптимизация» by itself, the tool turns drawing areas on, one area holds
  the left block only and reaches under the ground and over it («Назад»/«Показать»), the second the right one;
4 «Собрать и сыграть» — the areas switched off on the way in, saved, built as a draft (exit 0, a BSP), the last step read; the end card offers the next
  lesson.

usage: ux_lesson_mapgame.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import glob, math, os, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('mapgame')
e = L.e
L.start()

# ---------------------------------------------------------------- 1 history of one thing
L.part(0, 1, 4, 'История одной вещи')
Z = L.ground(0, 0)
L.aim([0, -560, Z + 420], [35, 90])


def one(m):
    t = (e.call(cmd='list', model=m) or {}).get('entities') or []
    return t[0]['origin'] if t else None


def drag_thing(m, dx, dy):
    o = one(m)
    p0, p1 = [o[0], o[1], o[2] + 16], [o[0] + dx, o[1] + dy, o[2] + 16]
    # a camera moved clear of the panels may see the thing behind a block of a later part: look from higher up
    for i in range(3):
        # no open spot from here (a block of a later part in the way): higher up first, the last try taps anyway
        if L.fit([p0, p1]) or i == 2:
            a = L.px(p0)
            L.tap(a)
            t = (e.call(cmd='list', model=m) or {}).get('entities') or []
            if t and t[0].get('selected'):
                break
        c = e.call(cmd='camera')
        L.aimed = ([c['pos'][0], c['pos'][1], c['pos'][2] + 500], c['ang'])
        e.call(cmd='camera', pos=L.aimed[0], ang=c['ang'])
        e.settle(6)
        L.cam = e.call(cmd='camera')
    L.drag(a, L.px(p1), frames=30)


c0 = one('wood_crate001a')
drag_thing('wood_crate001a', 320, 0)
L.done(0, 'the crate dragged')
c1 = one('wood_crate001a')
e.check(c1 and math.hypot(c1[0] - c0[0], c1[1] - c0[1]) >= 96, f'the crate went along the ground ({c0} -> {c1})')
e.inp({'key': 'Escape'}, frames=4)
d0 = one('oildrum001')
drag_thing('oildrum001', 0, -224)
L.done(1, 'the drum dragged')
L.back_show(1, '*', test=lambda: math.hypot(one('oildrum001')[0] - d0[0], one('oildrum001')[1] - d0[1]) >= 96, what='the drum moved')
d1 = one('oildrum001')
e.inp({'key': 'Escape'}, frames=4)
c = one('wood_crate001a')
L.tap_w([c[0], c[1], c[2] + 16])
L.reach('hist:header', area='card:view')
L.click('hist:header', frames=10)
L.done(2, 'the crate history open')
backs = sorted(k for k in L.rects() if k.startswith('hist:back:'))
if backs:
    e.reach(backs[-1], area='card:view')
    backs = sorted(k for k in L.rects() if k.startswith('hist:back:'))
e.check(len(backs) >= 1, f'a row to go back to ({backs})')
bottom = max(L.rects()[k][1] for k in backs) if backs else None
pick = [k for k in backs if L.rects()[k][1] == bottom]
if pick:
    L.click(pick[0], frames=10)
L.done(3, 'the crate back as it was')
c2 = one('wood_crate001a')
d2 = one('oildrum001')
e.check(c2 and math.hypot(c2[0] - c0[0], c2[1] - c0[1]) < 8, f'the crate stands where the lesson put it ({c0} vs {c2})')
e.check(d2 and math.hypot(d2[0] - d1[0], d2[1] - d1[1]) < 1, f'the drum stayed where it was dragged ({d1} vs {d2})')
e.check(L.labels('Вернуть к виду*') == 1, 'one undo step for the return')
e.shot('mapgame_history')

# ---------------------------------------------------------------- 2 own keys
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.part(4, 2, 4, 'Свои клавиши')


def keys(cmd):
    return (((e.ui() or {}).get('bind') or {}).get('keys') or {}).get(cmd)


def chord(m, k):
    e.inp({'key_down': m}, {'key': k}, {'key_up': m}, frames=6)
    e.settle(4)


vr = e.ui()['view_rect']
e.inp({'move': [(vr[0] + vr[2]) / 2, (vr[1] + vr[3]) / 2]}, frames=4)
e.check(keys('sel.duplicate') == 'Ctrl+D', f'«Копия рядом» starts on Ctrl+D ({keys("sel.duplicate")})')
chord('Shift', 'F1')
L.done(4, 'the key sheet')
e.check(((e.ui() or {}).get('windows') or {}).get('keys'), 'the sheet window is open')
e.shot('mapgame_sheet')
chord('Shift', 'F1')
e.check(not ((e.ui() or {}).get('windows') or {}).get('keys'), 'Shift+F1 again closes it')
chord('Control', ',')
L.click('settings:section:keys', frames=8)
L.done(5, 'the key page')
L.click('settings:keys_find', frames=4)
e.inp({'key_down': 'Control'}, {'key': 'A'}, {'key_up': 'Control'}, {'key': 'Backspace'}, {'text': 'копия рядом'}, frames=8)
L.click('keybind:key:sel.duplicate', frames=6)
L.done(6, 'the key waits')
chord('Control', 'J')
L.done(7, 'Ctrl+J taken')
e.check(keys('sel.duplicate') == 'Ctrl+J', f'«Копия рядом» on Ctrl+J ({keys("sel.duplicate")})')
L.click('keybind:reset:sel.duplicate', frames=6)
L.done(8, 'back as it was')
e.check(keys('sel.duplicate') == 'Ctrl+D', f'«Как было» puts it back on Ctrl+D ({keys("sel.duplicate")})')
e.check(not (((e.ui() or {}).get('bind') or {}).get('changed')), 'no own key left')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)

# ---------------------------------------------------------------- 3 build areas
L.part(9, 3, 4, 'Области сборки')
Z = L.ground(0, 0)
e.check((e.ui() or {}).get('work_mode') == 'opt', f'the part switches the work mode to «Оптимизация» ({(e.ui() or {}).get("work_mode")})')
L.aim([0, -1100, Z + 1300], [52, 90])
e.shot('mapgame_part3')


def areas():
    return ((e.ui() or {}).get('cordon') or {}).get('list') or []


def holds(a, x):
    b = a['boxes'][0]
    return b['lo'][0] < x < b['hi'][0] and b['lo'][1] < 0 < b['hi'][1]


if not L.rects().get('tool:Области'):
    L.click('group:opt', frames=6)
L.click('tool:Области')
L.done(9, '«Области» in hand')
e.check(((e.ui() or {}).get('cordon') or {}).get('edit'), 'the tool itself turns drawing areas on')
L.drag_w([-576, -160, L.ground(-576, -160)], [-256, 160, L.ground(-256, 160)], frames=20)
L.done(10, 'an area round the left block')
a = areas()
e.check(len(a) == 1 and holds(a[0], -416) and not holds(a[0], 416), f'the area holds the left block only ({a and a[0]["boxes"]})')
if a:
    b = a[0]['boxes'][0]
    e.check(b['lo'][2] < Z and b['hi'][2] > Z + 128, f'the area reaches under the ground and over the block ({b["lo"][2]:.0f} .. {b["hi"][2]:.0f})')
L.back_show(10, 'Новая область сборки*', test=lambda: len(areas()) == 1, what='the first area')
L.drag_w([256, -160, L.ground(256, -160)], [576, 160, L.ground(576, 160)], frames=20)
L.done(11, 'an area round the right block')
a = areas()
e.check(len(a) == 2 and holds(a[1], 416) and not holds(a[1], -416), f'the second area holds the right block only ({[x["name"] for x in a]})')
e.check(L.labels('Новая область сборки*') == 2, 'one undo step per area')
e.shot('mapgame_areas')
e.inp({'key': 'Escape'}, frames=4)

# ---------------------------------------------------------------- 4 build and play
L.part(12, 4, 4, 'Собрать и сыграть')
# the two areas of part 3 would leave the practice room out of the build
c = (e.ui() or {}).get('cordon') or {}
e.check(len(c.get('list') or []) == 2 and not c.get('build_boxes'), f'the part switches the areas off: the whole map builds ({c.get("active")}, {c.get("build_boxes")})')
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
L.done(12, 'saved', wait=80)
L.click('tool:Собрать', frames=10)
L.done(13, 'the build window is open')
L.click('build:mode:draft', frames=4)
L.click('build:go', frames=10)
job = {}
for _ in range(900):
    job = e.call(cmd='compile', op='status').get('job') or {}
    if job and not job.get('running', True):
        break
    time.sleep(1)
print('build:', {x: job.get(x) for x in ('mode', 'exit', 'why')})
e.check(job.get('exit') == 0, f'the lesson map builds ({job.get("exit")})')
L.done(14, 'built', wait=20)
e.check(L.wait_mark('lesson:ack', tries=20) is not None, 'the last step tells and has «Понятно»')
e.shot('mapgame_tell')
L.click('lesson:ack', frames=10)
L.done(15, '«Понятно»')
out = os.path.join(os.path.dirname(os.environ.get('WF_SHOTS', '.').rstrip('/\\')), 'out')
e.check(bool(glob.glob(out + '/**/*.bsp', recursive=True)), f'a BSP in {out}')
L.end_card(nxt='together', guide=['opt.cordon'])
sys.exit(L.finish())
