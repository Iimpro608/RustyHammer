"""«Обучение» → «Повернуть вещь и набросать кучу» by real input: a click on the crate the lesson put down,
«Вращать» from the «Вещи» row, a drag along the flat ring round the crate (its points as the handles report them),
then «Набросать» on the card. Asserts the result: the crate's yaw turned by a whole number of 5° steps and its
pitch and roll stayed; after «Набросать» the copies lie on the ground round it once they have settled;
«Назад» on the turn puts the crate straight again and «Показать» turns it.

usage: ux_lesson_turn.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import math, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson
from uxlib import lerp, dist

L = Lesson('turn')
e = L.e
L.start()
Z = L.ground(0, 0)
L.aim([160, -360, Z + 260], [30, 90])


def crates():
    return (e.call(cmd='list', model='wood_crate001a') or {}).get('entities') or []


def ang():
    c = crates()
    return c[0].get('angles') if c else None


e.check(len(crates()) == 1, f'one crate on the lesson map ({len(crates())})')
L.tap(L.px([160, 96, Z + 20]))
L.done(0, 'the crate picked')
if not L.rects().get('tool:Вращать'):
    L.click('group:things', frames=6)
L.click('tool:Вращать')
L.done(1, '«Вращать» in hand')
e.check(L.wait_mark('lesson:ghost', tries=20) is not None, 'the turn step draws the way along the ring')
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
if e.check(best is not None, f'a point of the flat ring in view, clear of the others ({best and round(best[0])})'):
    _, a, q = best
    e.inp({'move': a}, frames=4)
    e.check(((e.ui() or {}).get('handles') or {}).get('hover') == 'ring', 'the flat ring takes the pointer')
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 1}, {'drag': {'to': q, 'frames': 12}}, {'wait': 3}, frames=3)
    e.shot('turn_drag')
    e.inp({'release': 'left'}, frames=6)
L.done(2, 'the crate turned')
after = ang()
turned = ((after[1] - before[1]) + 180) % 360 - 180 if before and after else 0
e.check(abs(turned) >= 5 and abs(turned / 5 - round(turned / 5)) < 0.01, f'the yaw turned by whole 5° steps: {before} -> {after}')
e.check(before and after and abs(after[0] - before[0]) < 0.01 and abs(after[2] - before[2]) < 0.01, 'pitch and roll stayed')
L.back_show(2, 'Поворот', test=lambda: abs(((ang() or [0, 0, 0])[1] - before[1] + 180) % 360 - 180) >= 5, what='the turn')

e.inp({'move': [vr[0] + 40, vr[1] + 40]}, frames=4)
# marks are not clipped: on a short panel the button is below the fold until the card is scrolled to it
r = (e.reach('card:scatter', area='card:view') if hasattr(e, 'reach') else None) or L.rects().get('card:scatter')
L.click('card:scatter', frames=10)
end = time.time() + 30
while time.time() < end and (e.call(cmd='drop', op='status') or {}).get('active'):
    time.sleep(0.5)
L.done(3, 'a pile of crates')
last = (e.call(cmd='drop', op='status') or {}).get('last') or {}
print('pile', {k: last.get(k) for k in ('steps', 'sim_s', 'settled', 'deepest', 'outside', 'fastest', 'still', 'note')}, flush=True)
cs = crates()
# a crate is 40 high: on the ground or on one other crate, none hanging higher or sunk under the ground
low = [c for c in cs if -4 < c['origin'][2] - L.ground(c['origin'][0], c['origin'][1]) < 84]
e.check(len(cs) >= 4 and len(low) == len(cs), f'the copies lie on the ground or on each other ({len(low)} of {len(cs)})')
near = [c for c in cs if math.hypot(c['origin'][0] - 160, c['origin'][1] - 96) < 400]
e.check(len(near) == len(cs), f'and round the crate ({len(near)} of {len(cs)} within 400)')
e.shot('turn_pile')
L.end_card(nxt='build', guide=['tool.rotate'])
sys.exit(L.finish())
