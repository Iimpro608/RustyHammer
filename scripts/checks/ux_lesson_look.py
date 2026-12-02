"""«Обучение» → «Осмотреться» by real input: turn the view with the right button, fly with W, pick the barrel
the lesson put on its map, F to fly to it, «Понятно». Each step has to count itself from the editor's state;
the first two must not count before the view really moved. Then the end card (what was learned, the
«Справочник» link that opens F1 on that card, the next lesson), and «Дальше» starts lesson 2 on its own map.
Leaving and coming back: «Закончить» at step 3, the picker shows where it stopped, picking it goes on there.

usage: ux_lesson_look.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson
from uxlib import centre

L = Lesson('look')
e = L.e
L.start()
e.check(L.rects().get('lesson:card') is not None, 'the step card is up')
# nothing moved yet: the first step must still be waiting
e.settle(30)
e.check(L.lesson().get('step') == 0, f'turning is not counted before the view turns ({L.lesson()})')
e.shot('look_step1')

v = L.view()
mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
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
print('  flown', round(moved))
L.done(1, f'the view flew with W ({moved:.0f} units)')

# leave the lesson at step 3 and come back: the picker says where it stopped, picking it goes on there
L.click('lesson:stop', frames=10)
e.settle(20)
e.check(not L.lesson(), '«Закончить» puts the lesson away')
e.check(L.click('top:lessons', frames=10), 'the top bar has «Обучение»')
e.check(L.wait_mark('lesson:picker', tries=20) is not None, '«Обучение» in the top bar opens the picker')
e.shot('look_resume_picker')
L.click('lesson:pick:look', frames=10)
L.wait_running()
e.check(L.lesson().get('id') == 'look' and L.lesson().get('step') == 2, f'the lesson goes on at step 3 ({L.lesson()})')

# the barrel the lesson put on its map: aim at it from above and click it
g = L.ground(640, 480)
L.aim([640, -200, g + 700], [45, 90])
e.inp({'key': 'Escape'}, frames=4)
L.tap(L.px([640, 480, g + 22]))
L.done(2, 'the barrel is picked')
e.shot('look_picked')

L.aim([-800, -1600, g + 900], [30, 60])
e.inp({'move': mid}, {'wait': 2}, {'key': 'f'}, frames=10)
end = time.time() + 6
while L.lesson().get('step') == 3 and time.time() < end:
    time.sleep(0.2)
cam = e.call(cmd='camera')
d = sum((a - b) ** 2 for a, b in zip(cam['pos'], [640, 480, g])) ** 0.5
e.check(d <= 600, f'F flew the view to the barrel ({d:.0f} units away)')
L.done(3, 'F flew to the barrel')

e.check(L.wait_mark('lesson:ack', tries=20) is not None, 'the last step has «Понятно»')
e.shot('look_ack')
L.click('lesson:ack', frames=10)
L.done(4, '«Понятно»')

L.end_card(nxt='place', guide=['tool.select'])
# the link opens «Справочник» on that tool's card
L.click('lesson:guide:tool.select', frames=10)
e.check(L.wait_mark('guide:item:tool.select', tries=20) is not None, 'the link opens «Справочник» on the card of «Двигать»')
e.check(L.rects().get('guide:lesson:tool.select') is not None, 'that card links back to the lesson')
e.shot('look_guide')
e.inp({'key': 'Escape'}, frames=6)
e.check(L.wait_mark('lesson:next', tries=20) is not None, 'the end card stays after «Справочник»')
L.click('lesson:next', frames=10)
L.wait_running('place')
e.check(L.lesson().get('id') == 'place' and L.lesson().get('step') == 0, f'«Дальше» starts lesson 2 ({L.lesson()})')
e.shot('look_next')
sys.exit(L.finish())
