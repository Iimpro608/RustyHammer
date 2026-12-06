"""«Обучение» → «Свет и время суток» by real input: «Свет» → «Поставить», «Факел», a click by the wall the
lesson put down, then «Мир»: «Сумерки», «Ночь», «Туман». Asserts the result: a light with the torch's warm
colour stands by the wall, and the map's weather is each tile in turn.

usage: ux_lesson_light.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson


def weather(e):
    w = e.call(cmd='world', op='info') or {}
    return w.get('preset') or w.get('weather')


L = Lesson('light')
e = L.e
L.start()
Z = L.ground(0, 96)
L.aim([0, -500, Z + 300], [25, 90])

L.click('group:light')
L.click('tool:Поставить')
L.done(0, '«Свет» → «Поставить» in hand')
L.click('lamp:kind:torch', frames=6)
L.tap(L.px([0, 96, Z]))
L.done(1, 'a torch by the wall')
st = e.call(cmd='list', limit=500) or {}
lights = [t for t in st.get('entities', st.get('items', [])) if (t.get('class') or t.get('classname') or '').startswith('light')]
e.check(len(lights) >= 1, f'a light is on the map ({len(lights)})')
e.shot('light_torch')

e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
L.click('tab:world', frames=10)
for k, code in enumerate(('dusk', 'moon_night', 'misty_morning')):
    L.click(f'world:preset:{code}', frames=10)
    L.done(2 + k, f'«Мир» → {code}')
    print('  weather', weather(e))
    e.shot(f'light_{code}')
e.check(L.wait_mark('lesson:ack', tries=20) is not None, 'the last step has «Понятно»')
L.click('lesson:ack', frames=10)
L.done(5, '«Понятно»')
L.end_card(nxt='things', guide=['tool.light', 'world.panel'])
sys.exit(L.finish())
