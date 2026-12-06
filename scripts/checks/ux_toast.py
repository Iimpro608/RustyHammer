"""The toast keeps a readable width: whole words, at most three lines, at least TOAST_MIN points wide for a text
that long, clear of the open tool column, the panels at the bottom and the pointer.

egui gives an area the size it had the frame before as the room for its content, so a toast shown after a short
one used to wrap its words into that short width, letter groups on each line. Here a short refusal comes first
(Delete with nothing chosen, by real input), then long words of a hand edit and a still longer one, with the tools
of «Строить» open and the pointer where the action goes on. Run at 1280×800, WF_SCALE 1.0 and 1.25.

usage: ux_toast.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_WINDOW, WF_SCALE; any map, it is not saved)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until

TOAST_MIN = 280
LONG = [
    'Постройка стала обычными блоками (1): «Строить» её больше не правит',
    'Копии связаны между собой, как оригиналы: скопированная кнопка открывает скопированную дверь, а не старую. '
    'У копий свои имена, и то, что было направлено на оригинал, их не касается',
]

e = Ed()
e.wait_loaded()
e.settle(20)
SIZE = f"{os.environ.get('WF_WINDOW', '1600x900')} at {os.environ.get('WF_SCALE', '1.0')}"
crossed = lambda a, b: a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]
PANELS = ('keys:panel', 'starter:panel', 'lesson:card', 'lesson:offer', 'lesson:end', 'daylight:')


def toast_now():
    """The toast's frame in points, its line count, and what it must keep clear of, once it stands still."""
    until(lambda: e.ui().get('rects', {}).get('toast:frame'), 6)
    e.settle(3)
    u = e.ui()
    z = u.get('zoom') or 1.0
    rs = u.get('rects') or {}
    pt = lambda r: r and [round(v / z, 1) for v in r]
    others = {k: v for k, v in rs.items() if k.startswith(PANELS) or k == 'group:row:build'}
    return pt(rs.get('toast:frame')), u.get('toast_rows'), u.get('toast'), others, rs.get('toast:frame'), rs.get('view')


def case(name, text, pointer):
    if text is None:
        e.inp({'move': pointer}, {'wait': 2}, {'key': 'Delete'}, frames=4)
    else:
        e.inp({'move': pointer}, {'wait': 2}, frames=2)
        e.call(cmd='ui', toast=text)
    frame, rows, said, others, px, view = toast_now()
    e.shot(f'toast_{name}')
    if not e.check(bool(frame), f'{SIZE} {name}: a toast is shown ({said!r})'):
        return
    w = frame[2] - frame[0]
    hit = [k for k, v in others.items() if crossed(px, v)]
    near = [pointer[0] - 24, pointer[1] - 24, pointer[0] + 24, pointer[1] + 24]
    print(f'   {name}: {w:.0f} pt wide, {rows} lines, at {frame}')
    long = text is not None and len(text) > 40
    e.check(not long or w >= TOAST_MIN, f'{SIZE} {name}: a long toast is at least {TOAST_MIN} pt wide: {w:.0f}')
    e.check(rows is not None and 1 <= rows <= 3, f'{SIZE} {name}: the toast takes at most three lines: {rows}')
    e.check(view is None or (view[0] - 1 <= px[0] and px[2] <= view[2] + 1), f'{SIZE} {name}: the toast is inside the view: {px} in {view}')
    e.check(not hit, f'{SIZE} {name}: the toast lies clear of the tool column and the panels: over {hit}')
    e.check(not crossed(px, near), f'{SIZE} {name}: the toast keeps off the pointer {pointer}')
    until(lambda: not e.ui().get('rects', {}).get('toast:frame'), 6)


e.call(cmd='tool', name='select')
e.call(cmd='select', ids=[], clear=True)
tile = until(lambda: e.ui().get('rects', {}).get('group:build'), 6)
if e.check(bool(tile), f'{SIZE}: the «Строить» tile is on the strip'):
    e.click(centre(tile), frames=6)
    until(lambda: e.ui().get('rects', {}).get('group:row:build'), 6)
view = e.ui().get('rects', {}).get('view')
bottom_mid = [(view[0] + view[2]) / 2, view[3] - 30]
right_low = [view[2] - 60, view[3] - 40]
case('short', None, bottom_mid)
case('long', LONG[0], bottom_mid)
case('longer', LONG[1], right_low)
case('again_short', None, bottom_mid)
case('long_after', LONG[0], right_low)
sys.exit(1 if e.done() else 0)
