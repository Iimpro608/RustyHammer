"""The lesson follows the map both ways, by real input, on three lessons:
- «Блоки руками и резка»: a block drawn, then {Ctrl+Z} — the lesson goes back to the block step and says so in one
  line; «Назад» from the step after the block undoes the block (the map is as that step began); a block drawn
  where the step asks for a tool is named on the card with the way back, and «Начать шаг заново» takes it away;
- «Стена, комната и дом»: a wall, then a room, then two {Ctrl+Z} — back on the wall step, no walls left; redone;
- «Поставить и подвинуть вещь»: a barrel put on the ground, then {Ctrl+Z} — back on that step, no barrel.
The step's picture (`lesson:ghost`) is in the view on the steps that draw or place something.

usage: ux_lesson_back.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson


def depth(e):
    return len((e.call(cmd='history') or {}).get('undo', []))


def undo(e):
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)


def wait_step(L, k, secs=8):
    end = time.time() + secs
    while time.time() < end:
        if L.lesson().get('step') == k:
            return True
        time.sleep(0.2)
    return L.lesson().get('step') == k


def take(L, name):
    if not L.rects().get(name):
        if not L.rects().get('group:more:build'):
            L.click('group:build', frames=6)
        # «Полный» shows the whole group: the «…» row is there only in «Простой»
        if not L.wait_mark(name, tries=10):
            L.click('group:more:build', frames=6)
    L.click(name)


L = Lesson('blocks')
e = L.e
L.start()
Z = L.ground(0, 0)
L.aim([0, -700, Z + 900], [55, 90])
L.click('group:build')
L.done(0, '«Строить» open')
take(L, 'tool:Блок')
L.done(1, '«Блок» in hand')
e.check(L.wait_mark('lesson:ghost', tries=20) is not None, 'the block step draws where the block goes')
e.shot('back_ghost_block')
d0 = depth(e)
L.drag(L.px([-256, -32, Z]), L.px([256, 32, Z]))
L.done(2, 'a block')
e.check(depth(e) == d0 + 1, f'one step in the history for the block ({depth(e)})')

# (b) the block undone: the lesson is back on the block step, with its one line
undo(e)
e.check(wait_step(L, 2), f'Ctrl+Z after the block: back on the block step ({L.lesson().get("step")})')
e.check(L.wait_mark('lesson:note', tries=20) is not None, 'the card says the step was undone')
e.shot('back_undone')
L.drag(L.px([-256, -32, Z]), L.px([256, 32, Z]))
L.done(2, 'the block again')
e.check(L.wait_mark('lesson:note', tries=3) is None, 'the line goes once the step is done again')

# (d) a stray block where the step asks for «Резать»: the card names it and the way back
# right of the lesson card: on the left the near ground is under it at 1.25
L.drag(L.px([96, -300, Z]), L.px([224, -200, Z]))
e.check(L.wait_mark('lesson:why', tries=30) is not None, 'a block drawn on the «Резать» step: the card says what was done')
e.shot('back_stray')
# (c) «Начать шаг заново» takes the stray block away and stays on the step
dd = depth(e)
L.click('lesson:again', frames=10)
e.settle(10)
e.check(depth(e) == dd - 1 and L.lesson().get('step') == 3, f'«Начать шаг заново» undoes what was done on the step ({dd} → {depth(e)}, step {L.lesson().get("step")})')
e.check(L.wait_mark('lesson:why', tries=3) is None, 'the stray line is gone')
take(L, 'tool:Резать')
L.done(3, '«Резать» in hand')

# (a) «Назад» twice: back on the block step, and the block is undone with it
L.click('lesson:back', frames=10)
e.check(wait_step(L, 3), f'«Назад» goes to the step before ({L.lesson().get("step")})')
time.sleep(1.5)
e.check(L.lesson().get('step') == 3, f'«Назад» stays there with the tool still in hand ({L.lesson().get("step")})')
L.click('lesson:back', frames=10)
e.check(wait_step(L, 2), f'«Назад» again: on the block step ({L.lesson().get("step")})')
e.check(depth(e) == d0, f'the map is as the block step began: the block is undone ({depth(e)} vs {d0})')
e.shot('back_back')
take(L, 'tool:Блок')
L.drag(L.px([-256, -32, Z]), L.px([256, 32, Z]))
L.done(2, 'the block after «Назад»')

# «Стена, комната и дом»
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
L.click('lesson:stop', frames=10)
e.settle(20)
L2 = Lesson.__new__(Lesson)
L2.e, L2.id, L2.cam, L2.notes = e, 'build', None, []
L2.click('top:lessons', frames=10)
picked = L2.click('lesson:pick:build', frames=10) if L2.wait_mark('lesson:pick:build', tries=20) else False
if picked:
    L2.wait_running('build')
    Z = L2.ground(-176, -160)
    L2.aim([-50, -1250, Z + 1250], [55, 90])
    L2.click('group:build')
    L2.done(0, '«Строить» open')
    L2.click('tool:Стена')
    L2.drag(L2.px([-320, -520, Z]), L2.px([320, -520, Z]))
    L2.done(1, 'a wall')
    e.inp({'key': 'Escape'}, frames=4)
    L2.click('tool:Комната')
    L2.drag(L2.px([-320, -160, Z]), L2.px([-32, 128, Z]))
    L2.done(2, 'a room')
    undo(e)
    e.check(wait_step(L2, 2), f'room undone: back on the room step ({L2.lesson().get("step")})')
    undo(e)
    e.check(wait_step(L2, 1), f'wall undone too: back on the wall step ({L2.lesson().get("step")})')
    walls = [p for p in (e.call(cmd='house', op='info') or {}).get('parts', []) if p.get('kind') == 'wall']
    e.check(not walls, f'no walls left on the map ({len(walls)})')
    e.check(L2.wait_mark('lesson:ghost', tries=20) is not None, 'the wall step draws the wall and the drag')
    e.shot('back_build')
    # a wall drawn away from the picture does not count, and the card says where it belongs
    L2.click('tool:Стена')
    # well below the tool row over the top of the view, which the tab strip moved down
    L2.drag(L2.px([-320, 150, Z]), L2.px([320, 150, Z]))
    time.sleep(2)
    e.check(L2.lesson().get('step') == 1, f'a wall away from the picture does not pass the step ({L2.lesson().get("step")})')
    e.check(L2.wait_mark('lesson:why', tries=20) is not None, 'the card says it is not where shown')
    e.shot('back_elsewhere')
    undo(e)
    L2.click('lesson:show', frames=20)
    L2.done(1, 'the wall again by «Показать»')
    L2.click('lesson:stop', frames=10)
    e.settle(20)
else:
    e.check(False, 'the picker opens from a map for the second lesson')

# «Поставить и подвинуть вещь»
L2.click('top:lessons', frames=10)
L3 = Lesson.__new__(Lesson)
L3.e, L3.id, L3.cam, L3.notes = e, 'place', None, []
if L3.wait_mark('lesson:pick:place', tries=20) and L3.click('lesson:pick:place', frames=10):
    L3.wait_running('place')
    g = L3.ground(0, 0)
    L3.aim([0, -900, g + 650], [35, 90])
    L3.click('group:things')
    L3.done(0, '«Вещи» open')
    L3.click('tool:Поставить')
    L3.done(1, '«Поставить» in hand')
    e.check(L3.wait_mark('lesson:ghost', tries=20) is not None, 'the barrel step rings the place')
    L3.click('lesson:show', frames=20)
    L3.done(2, 'a barrel by «Показать»')
    undo(e)
    e.check(wait_step(L3, 2), f'barrel undone: back on its step ({L3.lesson().get("step")})')
    e.shot('back_place')
else:
    e.check(False, 'the picker opens from a map for the third lesson')
sys.exit(L.finish())
