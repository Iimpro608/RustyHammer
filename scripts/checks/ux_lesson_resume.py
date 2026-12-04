"""«Обучение» → «Дом» picked up again on its map after the map is opened anew, where undo
holds nothing of the lesson. A wall and a room are drawn by real input, the map is saved (Ctrl+S) and opened
again, the lesson goes on at the door, the first step of part 2; «Назад» must still give the room step with only the first wall on the
map: the lesson builds a fresh map up to that step from its own «Показать».

usage: ux_lesson_resume.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson


def walls(e):
    info = e.call(cmd='house', op='info') or {}
    # the lesson's ready house of part 4 stands to the east from the start: only the learner's site counts
    return [p for p in info.get('parts', []) if p.get('kind') == 'wall' and max(p['a'][0], p['b'][0]) < 500]


L = Lesson('home')
e = L.e
L.start()
Z = L.ground(-176, -160)
L.aim([-50, -1250, Z + 1250], [55, 90])
L.click('group:build')
L.done(0, '«Строить» open')
L.click('tool:Стена')
L.drag_w([-320, -520, Z], [320, -520, Z])
L.done(1, 'a wall')
e.inp({'key': 'Escape'}, frames=4)
L.click('tool:Комната')
L.drag_w([-320, -160, Z], [-32, 128, Z])
L.done(2, 'a room')
e.check(len(walls(e)) == 5, f'a wall and a room: five walls ({len(walls(e))})')
e.inp({'key': 'Escape'}, frames=4)
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=20)
end = time.time() + 15
while time.time() < end and e.call(cmd='status').get('dirty'):
    time.sleep(0.3)
path = e.call(cmd='status').get('file')
e.check(bool(path) and not e.call(cmd='status').get('dirty'), f'the lesson map is saved ({path})')

# opened anew: undo starts empty
e.call(cmd='open', path=path, force=True)
time.sleep(1)
end = time.time() + 60
while time.time() < end and not e.call(cmd='status').get('loaded'):
    time.sleep(0.3)
e.settle(30)
if L.lesson().get('id') != 'home':
    L.click('top:lessons', frames=10)
    L.click('lesson:pick:home', frames=10)
L.wait_running()
e.check(L.lesson().get('step') == 3 and L.lesson().get('part') == 2, f'the lesson goes on at the door step, part 2 ({L.lesson()})')
e.check(len(walls(e)) == 5, f'the reopened map keeps the five walls ({len(walls(e))})')
e.shot('resume_reopened')

L.click('lesson:back', frames=10)
end = time.time() + 90
while time.time() < end:
    st = e.call(cmd='status')
    if st.get('loaded') and st.get('file') != path and L.lesson().get('id') == 'home':
        break
    time.sleep(0.5)
e.settle(30)
time.sleep(2)
st = e.call(cmd='status')
e.check(st.get('file') != path, f'«Назад» starts a fresh lesson map ({st.get("file")})')
e.check(L.lesson().get('step') == 2 and L.lesson().get('part') == 1, f'«Назад» gives the room step, part 1 ({L.lesson()})')
w = walls(e)
e.check(len(w) == 1, f'only the first step\'s wall is on the map ({len(w)})')
e.check(L.wait_mark('lesson:note', tries=20) is not None, 'the card says the map was built up again')
L.aim([-50, -1250, Z + 1250], [55, 90])
e.shot('resume_back')
# the step goes on from here as usual
L.click('group:build')
L.click('tool:Комната')
L.drag_w([-320, -160, Z], [-32, 128, Z])
L.done(2, 'a room on the rebuilt map')
e.check(len(walls(e)) == 5, f'five walls again ({len(walls(e))})')
sys.exit(L.finish())
