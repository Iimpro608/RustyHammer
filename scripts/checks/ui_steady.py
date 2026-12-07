"""The layout stands still while nothing is pressed or moved: no panel, column or card swings between two places or
sizes from frame to frame. Such a swing lives at a boundary — a column that fits with taller lines, then does not,
then does again — and is too fast for a picture; the editor counts it itself (`ui` → `steady`: a mark or a window
area that went A, B, A over three frames with no input in them).

By real input on a new map, at the scale the editor was started with (WF_SCALE), for each window size in turn:
- every group is opened by its tile; with the pointer held on the column, then over the middle of the view, nothing
  swings;
- at the main sizes every tool of every group is taken by its line, then held: on the line and over the view;
- the keys panel opened and folded, «С чего начать» on the empty map, the catalogue and the tool card beside it.

usage: ui_steady.py   (env WF_PORT, WF_SHOTS, WF_TAG; SIZES="1280x800 1366x768 ..." to sweep other sizes;
MAIN="1280x800 ..." the sizes where every tool is taken; HOLD seconds of stillness per state, 1.2 by default)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, new_map

SIZES = (os.environ.get('SIZES') or
         '1280x800 1366x768 1600x900 1920x1080 1280x720 1280x740 1280x760 1280x780 1280x820 1280x840 1280x860 1280x880 1280x900 1440x810 1440x830 1440x850 1440x870').replace(',', ' ').split()
MAIN = (os.environ.get('MAIN') or '1280x800 1366x768 1600x900 1920x1080').replace(',', ' ').split()
HOLD = float(os.environ.get('HOLD') or 1.2)
# a lesson instead of the tools: each of its first STEPS steps at every size
LESSON = os.environ.get('LESSON')
STEPS = int(os.environ.get('STEPS') or 6)
# one move after the pause began is the view or a card settling after the last action; a layout that cannot
# settle moves again and again
MOVES = 3

if LESSON:
    from lessonlib import Lesson
    L = Lesson(LESSON)
    e = L.e
    e.wait_loaded()
    L.start()
else:
    e = Ed()
    e.wait_loaded()
    new_map(e, 'steady')
e.settle(20)
SCALE = os.environ.get('WF_SCALE', '1.0')
seen_red = set()


def ui():
    return e.ui() or {}


def steady():
    return ui().get('steady') or {}


def hold(what):
    """Nothing pressed or moved for HOLD seconds of the clock: the swings counted meanwhile are the layout's own."""
    e.settle(2)
    a = steady()
    t0 = time.time()
    while time.time() - t0 < HOLD:
        time.sleep(0.1)
    b = steady()
    grew = {}
    # a swing is A, B, A; a move is any change once the layout had time to settle after the last input
    # a blink is a thing gone from the screen and back within a few frames
    for kind in ('swings', 'moves', 'blinks'):
        before = a.get(kind) or {}
        for n, v in (b.get(kind) or {}).items():
            k = v[0] - (before.get(n) or [0])[0]
            # a label at the pointer that follows what lies under it as the view settles goes and comes once;
            # a layout that cannot settle does it again and again
            # a label whose text changes (a frame rate, a clock) keeps one side and moves the other: that is its
            # text, not the layout; a layout shift carries both sides along
            if kind != 'blinks' and sum(abs(p - q) > 0.5 for p, q in zip(v[1], v[2])) == 1:
                continue
            if k >= (1 if kind == 'swings' else MOVES):
                grew[f'{kind[:-1]} {n}'] = (k, v[1], v[2])
    frames = (b.get('still') or 0) - (a.get('still') or 0)
    if grew:
        key = (what, tuple(sorted(grew)))
        e.check(False, f'{what}: the layout moves with nothing pressed ({frames} still frames): ' +
                '; '.join(f'{n} ×{v[0]} between {[round(x) for x in v[1]]} and {[round(x) for x in v[2]]}' for n, v in grew.items()))
        if key not in seen_red:
            seen_red.add(key)
            e.shot('swing_' + ''.join(c if c.isalnum() else '_' for c in what)[:80])
        return False
    # many frames with nothing happening: who keeps asking for them
    ca, cb = a.get('causes') or {}, b.get('causes') or {}
    busy = sorted(((v - ca.get(n, 0), n) for n, v in cb.items() if v > ca.get(n, 0)), reverse=True)[:3]
    print(f'     {what}: still, {frames} frames' + (f'; repaints from {busy}' if frames > 40 and busy else ''), flush=True)
    return True


def resize(size):
    w, h = (float(x) for x in size.split('x'))
    e.inp({'resize': [w, h]}, frames=6)
    end = time.time() + 5
    while time.time() < end:
        win = ui().get('window_size')
        if win and abs(win[0] - w) < 2 and abs(win[1] - h) < 2:
            break
        time.sleep(0.1)
    e.settle(10)
    return ui().get('window_size')


def fresh():
    e.reset_input()
    for _ in range(3):
        e.inp({'key': 'Escape'}, frames=2)
    e.call(cmd='tool', name='select')
    e.settle(4)


def mid():
    v = (ui().get('rects') or {}).get('view')
    return [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2] if v else None


def lesson_steps():
    """Each step at every size: the card, the keys and the view's fit to the step's picture have to come to rest."""
    for k in range(STEPS):
        ls = L.lesson()
        if not ls:
            break
        for size in SIZES:
            win = resize(size)
            # the view glides to the step's picture once the step has stood a moment: the rest is judged after
            end = time.time() + 6
            while time.time() < end and L.rects().get('lesson:ghost_at') and not L.lesson().get('framed'):
                time.sleep(0.15)
            hold(f'{size} @{SCALE} lesson {LESSON} step {ls.get("step", k) + 1} (window {win})')
        L.click('lesson:skip', frames=10)
        e.settle(20)


groups = {} if LESSON else ui().get('group_tools') or {}
if LESSON:
    lesson_steps()
    SIZES = []
else:
    e.check(bool(groups), f'the report has the tools of each group ({list(groups)})')
first = True
for size in SIZES:
    win = resize(size)
    tag = f'{size} @{SCALE}'
    print(f'--- {tag}: window {win}', flush=True)
    fresh()
    # the empty map shows «С чего начать» until something stands on it
    if first:
        hold(f'{tag} empty map, «С чего начать»')
    for code, tools in groups.items():
        fresh()
        tile = e.mark(f'group:{code}')
        if tile is None:
            continue
        e.click(centre(tile), frames=6)
        col = e.mark(f'group:row:{code}')
        more = e.mark(f'group:more:{code}')
        if more:
            e.click(centre(more), frames=6)
            col = e.mark(f'group:row:{code}')
        hold(f'{tag} «{code}» open, pointer on its tile')
        if col:
            e.inp({'move': centre(col)}, {'wait': 2}, frames=3)
            hold(f'{tag} «{code}» open, pointer on the column')
        m = mid()
        if m:
            e.inp({'move': m}, {'wait': 2}, frames=3)
            hold(f'{tag} «{code}» open, pointer over the view')
        if size not in MAIN:
            continue
        # each tool as [its id, its line's name]
        for _, t in tools:
            fresh()
            tile = e.mark(f'group:{code}')
            e.click(centre(tile), frames=6)
            if e.mark(f'group:more:{code}'):
                e.click(centre(e.mark(f'group:more:{code}')), frames=6)
            line = e.mark(f'tool:{t}')
            if line is None:
                # a group of one tool is taken by its tile
                if len(tools) > 1:
                    continue
            else:
                e.click(centre(line), frames=8)
            hold(f'{tag} «{t}» in hand, pointer on its line')
            m = mid()
            if m:
                e.inp({'move': m}, {'wait': 2}, frames=3)
                hold(f'{tag} «{t}» in hand, pointer over the view')
            # the keys panel folded by its title, then opened again
            k = e.mark('keys:toggle')
            if k:
                e.click(centre(k), frames=6)
                e.inp({'move': m or centre(k)}, {'wait': 2}, frames=3)
                hold(f'{tag} «{t}» in hand, keys panel switched')
                e.click(centre(e.mark('keys:toggle') or k), frames=6)
    if first:
        first = False
        fresh()
        # something on the map: «С чего начать» goes and the corner is the keys' and the light switch's
        e.call(cmd='place', **{'class': 'light'}, pos=[0, 0, 64], ground=False)
        e.settle(10)
        hold(f'{tag} a thing on the map')
fresh()
print('FAILS:', len(e.fails))
sys.exit(1 if e.fails else 0)
