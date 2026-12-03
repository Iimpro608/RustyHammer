"""A lesson entered from «С чего начать» and walked by its own «Показать» buttons, through input.

Start screen → «Новая карта» → the empty map's tiles → «Учиться по шагам…» → the lesson's tile: the lesson
has to run on that same map (no second new map) with the tiles out of its way. Then every step: «Показать»
when the card has it (the step must count itself after it), «Пропустить» otherwise. The steps the card
could not show are listed, so a lesson's gaps are visible. usage: ux_lesson_show.py <lesson id> [...]
(editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre

IDS = sys.argv[1:] or ['build']
e = Ed()


def rects():
    return (e.ui() or {}).get('rects') or {}


def wait_mark(name, tries=60, frames=6):
    for _ in range(tries):
        r = rects().get(name)
        if r:
            return r
        e.settle(frames)
    return None


def click(name, frames=8, tries=20):
    r = wait_mark(name, tries=tries, frames=4)
    if not r:
        e.check(False, f'«{name}» on screen')
        return False
    e.inp({'move': centre(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
    return True


def lesson():
    return (e.ui() or {}).get('lesson') or {}


e.settle(20)
for n, lid in enumerate(IDS):
    if n:
        click('menu:Файл', frames=6)
        click('file:file.close', frames=20)
    e.check(click('start:new', frames=8), f'{lid}: the start screen has «Новая карта»')
    click('newmap:name', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': f'Пустая {lid}'}, frames=4)
    click('newmap:create', frames=10)
    for _ in range(600):
        if e.call(cmd='status').get('loaded'):
            break
        time.sleep(0.5)
    e.settle(30)
    f0 = e.call(cmd='status').get('file')
    e.check(wait_mark('starter:lessons', tries=30) is not None, f'{lid}: the empty map\'s tiles offer «Учиться по шагам…»')
    e.shot(f'{lid}_starter')
    click('starter:lessons', frames=10)
    e.check(wait_mark('lesson:picker', tries=10) is not None, f'{lid}: it opens the lesson picker')
    e.shot(f'{lid}_picker_here')
    # the picker scrolls: a tile below the fold has a rect a click would miss
    e.reach(f'lesson:pick:{lid}', area='lesson:list')
    click(f'lesson:pick:{lid}', frames=10)
    for _ in range(40):
        if lesson():
            break
        e.settle(6)
    st = e.call(cmd='status')
    e.check(lesson().get('id') == lid and lesson().get('step') == 0, f'{lid}: the lesson starts at step 1 ({lesson()})')
    e.check(st.get('file') == f0, f'{lid}: on the same map ({f0} -> {st.get("file")})')
    e.check('starter:terrain' not in rects(), f'{lid}: the tiles step aside for the lesson')
    e.shot(f'{lid}_card')
    of = lesson().get('of') or 0
    shown, skipped, stuck = [], [], []
    for k in range(of):
        ls = lesson()
        # a step this build has no tool for is passed over by the lesson itself
        if ls and (ls.get('step') or 0) > k:
            continue
        if not ls or ls.get('step') != k:
            e.check(False, f'{lid}: step {k + 1} is on the card ({ls})')
            break
        if wait_mark('lesson:show', tries=3, frames=3):
            click('lesson:show', frames=10)
            ok = False
            # a held stroke plays for several seconds: wait by the clock, not by frames
            end = time.time() + 25
            while time.time() < end:
                ls = lesson()
                if not ls or (ls.get('step') or 0) > k:
                    ok = True
                    break
                time.sleep(0.3)
            if ok:
                shown.append(k + 1)
            else:
                stuck.append(k + 1)
                e.shot(f'{lid}_show_stuck_{k + 1}')
                tt = (e.ui() or {}).get('terrain_tool') or {}
                print(f'  stuck {k + 1}: lesson {lesson()}, brush {tt.get("brush")}, swatch {tt.get("swatch")}, pair {tt.get("pair")}, note {tt.get("note")}, at {tt.get("at")}')
                click('lesson:skip', frames=8)
            e.check(ok, f'{lid}: step {k + 1} counts itself after «Показать»')
        else:
            skipped.append(k + 1)
            click('lesson:skip', frames=8)
        e.settle(4)
    # a pile still falling refuses map requests: wait it out
    end = time.time() + 30
    while time.time() < end and (e.call(cmd='drop', op='status') or {}).get('active'):
        time.sleep(0.5)
    parts = (e.call(cmd='house', op='info') or {}).get('parts') or []
    kinds = {}
    for p in parts:
        kinds[p.get('kind')] = kinds.get(p.get('kind'), 0) + 1
    print(f'  {lid}: built parts {kinds}; walls z {[p.get("bottom") for p in parts if p.get("kind") == "wall"][:4]}')
    e.call(cmd='camera', pos=[-50, -1100, 700], ang=[30, 90])
    e.settle(30)
    e.shot(f'{lid}_shown')
    print(f'  {lid}: shown {shown}; no «Показать» {skipped}; stuck {stuck}')
    for x in ('lesson:card',):
        if x in rects():
            click('lesson:stop', frames=6)

sys.exit(1 if e.done() else 0)
