"""«Обучение» → «Уронить вещь на землю» by real input: a click on the barrel hanging in the air, then «Уронить» on
its card. Asserts the result: the barrel hangs at the start and rests on the ground after the drop, the end card.

usage: ux_lesson_drop.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson


def barrel(e):
    st = e.call(cmd='list', limit=500) or {}
    b = [t for t in st.get('entities', st.get('items', [])) if 'oildrum' in (t.get('model') or '').lower()]
    return b[0] if b else {}


def z_of(t):
    o = t.get('origin') or t.get('pos') or [0, 0, 0]
    if isinstance(o, str):
        o = [float(x) for x in o.split()]
    return float(o[2])


L = Lesson('drop')
e = L.e
L.start()
g = L.ground(192, 96)
L.aim([192, -500, g + 420], [30, 90])
z0 = z_of(barrel(e))
e.check(z0 > g + 100, f'the barrel hangs in the air at the start (z {z0:.0f}, ground {g:.0f})')
e.shot('drop_start')
L.tap(L.px([192, 96, z0 + 24]))
L.done(0, 'the barrel picked')
e.check(L.click('card:Уронить', frames=10), '«Уронить» on the card')
L.done(1, 'the barrel dropped', wait=120)
z1 = z_of(barrel(e))
e.check(abs(z1 - g) < 24, f'the barrel rests on the ground (z {z1:.0f}, ground {g:.0f})')
e.shot('drop_done')
L.end_card(nxt='build')
sys.exit(L.finish())
