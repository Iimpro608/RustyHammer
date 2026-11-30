"""«Обучение» → «Сцена на природе» end to end through input; every step must count itself, then a draft build.
usage: ux_lesson_nature.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('nature')
e = L.e
L.start([0, -1700, 1500], [45, 90])
L.click('group:ground')
L.done(0, '«Земля» open')
L.click('tool:Лепить')
L.done(1, '«Лепить» in hand')
L.click('terrain:brush:raise', frames=4)
# back and forth over one place: a press held still stops rising after a little
L.stroke([[100, 250, 0], [300, 250, 0], [100, 250, 0], [300, 250, 0], [100, 250, 0], [300, 250, 0]], hold=400)
L.done(2, 'a hill')
L.click('terrain:brush:stamp', frames=4)
L.click('terrain:stamp:pit', frames=4)
L.tap(L.px([-450, -100, 0]))
L.done(3, 'a pit')
e.shot('lesson_hill_pit')
L.click('terrain:brush:blur', frames=4)
L.stroke([[-450, -300, 0], [-250, -100, 0], [0, 100, 0], [400, 300, 0]])
L.done(4, 'blurred')
L.click('tool:Вода', frames=6)
# the «Вода» tool arms the drawing itself: a drag on the ground makes the water
L.drag(L.px([-650, -300, 0]), L.px([-250, 100, 0]))
L.done(5, 'a pond')
e.shot('lesson_pond')
L.click('tool:Красить', frames=6)
# as the card says: the colour the hill does not have yet; the first tile, and the second if the first changed nothing
for sw in ('paint:swatch:0', 'paint:swatch:1'):
    L.click(sw, frames=4)
    for _ in range(3):
        L.stroke([[0, 200, 0], [300, 350, 0], [100, 450, 0]], hold=300)
    if (L.lesson().get('moved') or [0, 0, 0])[2] >= 64 or L.lesson().get('step') != 6:
        break
print('  ground moved', L.lesson().get('moved'))
L.done(6, 'painted')
e.shot('lesson_paint')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
e.inp({'key': '1'}, frames=4)
L.click('tool:Растения')
L.click('foliage:preset:forest', frames=6)
L.stroke([[-600, 500, 0], [0, 650, 0], [600, 500, 0]], per=10)
L.done(7, 'trees around the hill')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
# weather lives on the «Мир» tab of the right panel
L.click('tab:world', frames=10)
L.click('world:preset:misty_morning', frames=10)
L.done(8, 'misty morning')
e.shot('lesson_world')
L.save_and_build(9)
sys.exit(L.finish())
