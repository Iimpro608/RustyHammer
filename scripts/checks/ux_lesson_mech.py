"""«Обучение» → «Дверь, кнопка и связь» by real input on the two blocks the lesson puts on its map: the tall
one becomes a sliding door, the small one a button, «Добавить действие» → the door → «Открыть». Then, beyond
the lesson, the map is saved and built as a draft and the BSP must hold the door, the button and its
OnPressed → the door, Open.

usage: ux_lesson_mech.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import glob, os, re, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson
import newmap_bsp as B

L = Lesson('mech')
e = L.e
L.start()
Z = L.ground(0, 0)
# both blocks stand beside the new map's spawn point at 0, 0
L.aim([152, -520, Z + 200], [15, 90])

L.tap(L.px([192, -8, Z + 60]))
L.done(0, 'the tall block picked')
L.click('mech:make:slide', frames=10)
L.done(1, 'the block is a sliding door')
e.shot('mech_door')
L.tap(L.px([96, -8, Z + 48]))
e.settle(10)
L.click('mech:make:button', frames=10)
L.done(2, 'the small block is a button')
L.click('mech:add', frames=6)
L.tap(L.px([192, -8, Z + 30]))
L.click('mech:act:Open', frames=10)
L.done(3, 'the button opens the door')
e.shot('mech_link')
L.end_card(nxt='mech2')

# beyond the lesson: the result in a built map
L.click('lesson:end_close', frames=6)
e.check(L.rects().get('lesson:end') is None, '«Закрыть» puts the end card away')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
L.click('tool:Собрать', frames=10)
L.click('build:mode:draft', frames=4)
L.click('build:go', frames=10)
job = {}
for _ in range(900):
    job = e.call(cmd='compile', op='status').get('job') or {}
    if job and not job.get('running', True):
        break
    time.sleep(1)
e.check(job.get('exit') == 0, f'the map builds ({job.get("exit")})')
out = os.path.join(os.path.dirname(os.environ.get('WF_SHOTS', '.').rstrip('/\\')), 'out')
bsps = sorted(glob.glob(out + '/**/*.bsp', recursive=True), key=os.path.getmtime)
if bsps:
    text = B.lump(open(bsps[-1], 'rb').read(), 0).decode('latin1', errors='replace').replace('\x1b', ',')
    ents = [dict(re.findall(r'"([^"]+)" "([^"]*)"', b)) for b in re.findall(r'\{[^{}]*\}', text)]
    door = [x for x in ents if x.get('classname') == 'func_door' and x.get('model', '').startswith('*')]
    button = [x for x in ents if x.get('classname') == 'func_button' and x.get('model', '').startswith('*')]
    to = (button[0].get('OnPressed') or '').split(',') if button else []
    e.check(bool(door and button and len(to) > 1 and to[1] == 'Open' and to[0] == door[0].get('targetname')),
            f'BSP: the door, the button and its OnPressed → the door, Open: {door} {button}')
else:
    e.check(False, f'a BSP in {out}')
sys.exit(L.finish())
