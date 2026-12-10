"""The lesson follows the map both ways, by real input, on three lessons:
- «Блоки»: a block drawn, then {Ctrl+Z} — the lesson goes back to the block step and says so in one
  line; «Назад» from the step after the block undoes the block (the map is as that step began); a block drawn
  where the step asks for a tool is named on the card with the way back, and «Начать шаг заново» takes it away;
- «Стена, комната и дом»: a wall, then a room, then two {Ctrl+Z} — back on the wall step, none of the learner's walls left; redone;
- «Первые шаги», part 2 reached by «Пропустить» across the part border: a barrel put on the ground, then {Ctrl+Z} — back on that step, no barrel.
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
    L.take(name, 'build')


L = Lesson('blockwork')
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
L.drag_w([-256, -32, Z], [256, 32, Z])
L.done(2, 'a block')
e.check(depth(e) == d0 + 1, f'one step in the history for the block ({depth(e)})')

# (b) the block undone: the lesson is back on the block step, with its one line
undo(e)
e.check(wait_step(L, 2), f'Ctrl+Z after the block: back on the block step ({L.lesson().get("step")})')
e.check(L.wait_mark('lesson:note', tries=20) is not None, 'the card says the step was undone')
e.shot('back_undone')
L.drag_w([-256, -32, Z], [256, 32, Z])
L.done(2, 'the block again')
e.check(L.wait_mark('lesson:note', tries=3) is None, 'the line goes once the step is done again')

# (d) a stray block where the step asks for «Резать»: the card names it and the way back
L.drag_w([-256, -400, Z], [-128, -300, Z])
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
L.drag_w([-256, -32, Z], [256, 32, Z])
L.done(2, 'the block after «Назад»')
take(L, 'tool:Резать')
L.done(3, '«Резать» in hand')
b = (e.call(cmd='brush', op='info') or {}).get('bounds')
lo, hi = (b[0], b[1]) if isinstance(b, list) and len(b) == 2 else ((b or {}).get('min'), (b or {}).get('max'))
top = (hi or [0, 0, Z + 128])[2]
L.drag_w([64, (lo or [0, -64])[1] + 16, top], [64, (hi or [0, 64])[1] - 16, top], frames=14)
e.inp({'key': 'Enter'}, frames=8)
L.done(4, 'the block cut')

# across the part border: «Назад» from the first step of part 2 lands in part 1 with the cut taken back
e.check(wait_step(L, 5) and L.lesson().get('part') == 2, f'the cut opens part 2 ({L.lesson().get("step")}, part {L.lesson().get("part")})')
cuts = L.labels('Разрезать блок')
L.click('lesson:back', frames=10)
e.check(wait_step(L, 4), f'«Назад» from part 2 goes to the last step of part 1 ({L.lesson().get("step")})')
time.sleep(1.5)
ls = L.lesson()
e.check(ls.get('step') == 4 and ls.get('part') == 1 and ls.get('part_at') == 0, f'the card heads part 1 again ({ls.get("part")}, from step {ls.get("part_at")})')
e.check(L.labels('Разрезать блок') == cuts - 1, f'and the cut is taken back ({cuts} -> {L.labels("Разрезать блок")})')
e.shot('back_part_border')
L.click('lesson:show', frames=20)
if not e.check(wait_step(L, 5, 15) and L.lesson().get('part') == 2, f'«Показать» cuts again and the lesson is in part 2 ({L.lesson().get("step")})'):
    e.shot('back_part_border_show')
    # what «Показать» would select: the block at the point the lesson file names
    print('select at the shown point:', e.call(cmd='brush', op='select', at=[-128, 0, 64]), 'ground', Z, flush=True)

# «Дом»
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
L.click('lesson:stop', frames=10)
e.settle(20)
L2 = Lesson.__new__(Lesson)
L2.e, L2.id, L2.cam, L2.notes = e, 'home', None, []
L2.click('top:lessons', frames=10)
picked = L2.click('lesson:pick:home', frames=10) if L2.wait_mark('lesson:pick:home', tries=20) else False
if picked:
    L2.wait_running('home')
    # a lesson picked on the learning map works at a place of its own: the points below are from it
    OX, OY = (L2.lesson().get('at') or [0, 0])[:2]
    print('home at', OX, OY, flush=True)
    Z = L2.ground(OX - 176, OY - 160)
    L2.aim([OX - 50, OY - 1250, Z + 1250], [55, 90])
    L2.click('group:build')
    L2.done(0, '«Строить» open')
    L2.click('tool:Стена')
    L2.drag_w([OX - 320, OY - 520, Z], [OX + 320, OY - 520, Z])
    L2.done(1, 'a wall')
    e.inp({'key': 'Escape'}, frames=4)
    L2.click('tool:Комната')
    L2.drag_w([OX - 320, OY - 160, Z], [OX - 32, OY + 128, Z])
    L2.done(2, 'a room')
    undo(e)
    e.check(wait_step(L2, 2), f'room undone: back on the room step ({L2.lesson().get("step")})')
    undo(e)
    e.check(wait_step(L2, 1), f'wall undone too: back on the wall step ({L2.lesson().get("step")})')
    # the ready house of the lesson's part 4 stands to the east from the start
    walls = [p for p in (e.call(cmd='house', op='info') or {}).get('parts', []) if p.get('kind') == 'wall' and max(p['a'][0], p['b'][0]) < OX + 500 and min(p['a'][1], p['b'][1]) > OY - 1000 and max(p['a'][1], p['b'][1]) < OY + 1000]
    e.check(not walls, f'no walls left on the map ({len(walls)})')
    e.check(L2.wait_mark('lesson:ghost', tries=20) is not None, 'the wall step draws the wall and the drag')
    e.shot('back_build')
    # a wall drawn away from the picture does not count, and the card says where it belongs
    L2.click('tool:Стена')
    # well below the tool row over the top of the view, which the tab strip moved down
    L2.drag_w([OX - 320, OY + 150, Z], [OX + 320, OY + 150, Z])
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

# «Первые шаги», part 2
L2.click('top:lessons', frames=10)
L3 = Lesson.__new__(Lesson)
L3.e, L3.id, L3.cam, L3.notes = e, 'basics', None, []
if L3.wait_mark('lesson:pick:basics', tries=20) and L3.click('lesson:pick:basics', frames=10):
    L3.wait_running('basics')
    for _ in range(5):
        n = L3.lesson().get('step')
        L3.click('lesson:skip', frames=8)
        wait_step(L3, n + 1)
    e.check(L3.lesson().get('step') == 5 and L3.lesson().get('part') == 2, f'«Пропустить» crosses into part 2 ({L3.lesson().get("step")}, part {L3.lesson().get("part")})')
    time.sleep(1.5)
    g = L3.ground(0, 0)
    L3.aim([0, -900, g + 650], [35, 90])
    L3.click('group:things')
    L3.done(5, '«Вещи» open')
    L3.click('tool:Поставить')
    L3.done(6, '«Поставить» in hand')
    e.check(L3.wait_mark('lesson:ghost', tries=20) is not None, 'the barrel step rings the place')
    L3.click('lesson:show', frames=20)
    L3.done(7, 'a barrel by «Показать»')
    undo(e)
    e.check(wait_step(L3, 7), f'barrel undone: back on its step ({L3.lesson().get("step")})')
    e.shot('back_place')
else:
    e.check(False, 'the picker opens from a map for the third lesson')
sys.exit(L.finish())
