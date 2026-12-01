"""«Обучение» → «Дверь и кнопка» end to end through input; every step must count itself, then a draft build
whose BSP has the door, the button and the button's OnPressed → Open of the door.
usage: ux_lesson_door.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import glob, os, re, sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson
import newmap_bsp as B

L = Lesson('door')
e = L.e
L.start([0, -700, 420], [30, 90])
L.click('group:build')
L.done(0, '«Строить» open')
if not L.rects().get('tool:Блок'):
    L.click('group:more:build', frames=6)
L.click('tool:Блок')
L.done(1, '«Блок» in hand')
L.drag(L.px([-32, -8, 0]), L.px([32, 0, 0]))
L.done(2, 'a narrow block')
L.click('mech:make:slide', frames=10)
L.done(3, 'the block is a sliding door')
e.shot('lesson_door')
if not L.rects().get('tool:Блок'):
    if not L.rects().get('group:more:build'):
        L.click('group:build', frames=6)
    L.click('group:more:build', frames=6)
    L.click('tool:Блок')
L.drag(L.px([-112, -8, 0]), L.px([-96, 0, 0]))
L.done(4, 'a small block')
L.click('mech:make:button', frames=10)
L.done(5, 'the small block is a button')
L.click('mech:add', frames=6)
L.tap(L.px([0, -4, 24]))
L.click('mech:act:Open', frames=10)
L.done(6, 'the button opens the door')
e.shot('lesson_link')
L.save_and_build(7)

# the build itself: door, button and the output between them reach the BSP (the runner's out folder sits
# beside its shots folder)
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
