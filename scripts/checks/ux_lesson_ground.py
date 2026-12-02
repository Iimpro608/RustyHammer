"""«Обучение» → «Земля» by real input: a hill with «Поднять», a pit with «Опустить», «Сгладить» over the slope,
the slope painted, a pond dragged over the pit, trees from the catalogue brushed by the hill. Asserts the
result from the ground itself: the hill really rose, the pit really sank, the blend changed.

usage: ux_lesson_ground.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('ground')
e = L.e
L.start()
Z = L.ground(0, 0)
L.aim([0, -1700, Z + 1500], [45, 90])

L.click('group:ground')
L.click('tool:Лепить')
L.done(0, '«Лепить» in hand')
L.click('terrain:brush:raise', frames=4)
hill = [[100, 250, Z], [300, 250, Z]] * 3 + [[200, 250, Z]]
for _ in range(3):
    if (L.lesson().get('step') or 0) > 1:
        break
    L.stroke(hill, hold=400)
g_hill = L.ground(200, 250)
e.check(g_hill - Z >= 72, f'the hill rose ({g_hill - Z:.0f} units)')
L.done(1, 'a hill')

L.click('terrain:brush:lower', frames=4)
pit = [[-500, -100, Z], [-300, -100, Z]] * 3 + [[-400, -100, Z]]
for _ in range(3):
    if (L.lesson().get('step') or 0) > 2:
        break
    L.stroke(pit, hold=400)
g_pit = L.ground(-400, -100)
e.check(Z - g_pit >= 48, f'the pit sank ({Z - g_pit:.0f} units)')
L.done(2, 'a pit')
e.shot('ground_hill_pit')

L.click('terrain:brush:smooth', frames=4)
L.stroke([[0, 100, Z], [200, 400, Z], [400, 250, Z]])
L.done(3, 'the slope smoothed')

e.inp({'key': 'Escape'}, frames=4)
if not L.rects().get('tool:Красить'):
    # Esc put the tool down and closed «Земля»
    L.click('group:ground', frames=6)
L.click('tool:Красить', frames=6)
for sw in ('paint:swatch:0', 'paint:swatch:1'):
    L.click(sw, frames=4)
    for _ in range(3):
        L.stroke([[0, 200, Z], [300, 350, Z], [100, 450, Z]], hold=300)
    if (L.lesson().get('moved') or [0, 0, 0])[2] >= 64 or L.lesson().get('step') != 4:
        break
print('  ground moved', L.lesson().get('moved'))
L.done(4, 'the slope painted')
e.shot('ground_paint')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
if not L.rects().get('tool:Вода'):
    # Esc put the tool down and closed «Земля»
    L.click('group:ground', frames=6)
L.click('tool:Вода', frames=6)
L.drag(L.px([-650, -300, Z]), L.px([-150, 100, Z]))
L.done(5, 'a pond over the pit')
e.shot('ground_pond')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
L.click('group:things')
L.click('tool:Растения')
e.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'tree'}, frames=20)
e.settle(20)
if L.wait_mark('model:0', tries=6):
    L.click('model:0')
else:
    L.notes.append('the catalogue has no stock tree: the trees step cannot be done on a new map')
L.stroke([[-200, 600, Z], [200, 700, Z], [600, 600, Z]], per=10)
# steps 7 and 8 wait for «Река» and «Область» from other builds
L.done(8, 'trees by the hill')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
e.shot('ground_trees')
L.end_card(nxt='light', guide=['tool.terrain'])
sys.exit(L.finish())
