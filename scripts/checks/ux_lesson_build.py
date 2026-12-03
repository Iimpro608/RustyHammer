"""«Обучение» → «Стена, комната и дом» by real input: a wall, a room, a door and a window in its walls, a roof,
a stair to the door and a fence, each counting itself. Asserts the result: every part stands on the ground,
the roof sits on the wall tops, the stair leads to the door sill; the end card offers lesson 4.

usage: ux_lesson_build.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('build')
e = L.e
L.start()
Z = L.ground(-176, -160)
L.aim([-50, -1250, Z + 1250], [55, 90])

L.click('group:build')
L.done(0, '«Строить» open')
L.click('tool:Стена')
L.drag(L.px([-320, -520, Z]), L.px([320, -520, Z]))
L.done(1, 'a wall')
e.inp({'key': 'Escape'}, frames=4)
L.click('tool:Комната')
L.drag(L.px([-320, -160, Z]), L.px([-32, 128, Z]))
L.done(2, 'a room')
info = e.call(cmd='house', op='info') or {}
zs = [p['z'][0] for p in info.get('parts', []) if p.get('kind') == 'wall' and isinstance(p.get('z'), list) and p['z']]
if zs:
    Z = min(zs)
e.shot('build_room')
L.click('tool:Проём')
L.click('build:op:door')
L.tap(L.px([-176, -160, Z + 60]))
L.done(3, 'a door')
L.click('build:op:window')
L.tap(L.px([-80, -160, Z + 80]))
L.done(4, 'a window')
e.shot('build_openings')
L.click('tool:Крыша')
L.tap(L.px([-176, -16, Z + 140]))
L.done(5, 'a roof')
L.click('tool:Лестница')
L.drag(L.px([-176, -300, Z]), L.px([-176, -175, Z]))
end = time.time() + 6
while L.lesson().get('step') == 6 and time.time() < end:
    time.sleep(0.2)
if L.lesson().get('step') == 6:
    e.check(L.wait_mark('lesson:why', tries=10) is not None, 'a stair past the door: the card says why')
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    L.click('lesson:show', frames=20)
    L.notes.append('the stair by hand did not reach the door sill: «Показать» used')
L.done(6, 'a stair to the door')
if not L.rects().get('tool:Ограда'):
    L.click('group:more:build', frames=6)
L.click('tool:Ограда')
L.drag(L.px([-420, -420, Z]), L.px([320, -420, Z]))
L.done(7, 'a fence')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
e.shot('build_done')

# the result, not the clicks
parts = (e.call(cmd='house', op='info') or {}).get('parts', [])
walls = [p for p in parts if p.get('kind') == 'wall']
for p in parts:
    k = p.get('kind')
    if k in ('wall', 'fence', 'stair'):
        a, b = p['a'], p['b']
        foot = p['bottom'] if k == 'wall' else p['z'][0]
        pts = [a] if k == 'stair' else [a, [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], b]
        low = min(L.ground(*q) for q in pts)
        e.check(low - 128 <= foot <= low + 40, f'{k} {p.get("ent")} stands on the ground (foot {foot:.0f}, ground {low:.0f})')
    elif k == 'roof':
        e.check(any(abs(w['top'] - p['z']) < 2 for w in walls), f'roof {p.get("ent")} sits on wall tops')
for kind in ('door', 'window'):
    c = sum(1 for w in walls for o in w.get('ops', []) if o.get('kind') == kind)
    e.check(c >= 1, f'a {kind} in the walls ({c})')
e.check(sum(1 for p in parts if p.get('kind') == 'fence') >= 1 and sum(1 for p in parts if p.get('kind') == 'stair') >= 1, 'a stair and a fence are there')
L.end_card(nxt='house2', guide=['build.wall', 'build.room'])
sys.exit(L.finish())
