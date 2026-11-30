"""«Обучение» → «Дом с комнатами…» end to end through input: the lesson picked on the start screen makes a
fresh map, every step is done by mouse and keys the way the card says, and each step must count itself
done from the editor's state (no «Далее»). A step that does not move on within the wait is a FAIL and is
skipped with «Пропустить», so one stuck step does not hide the rest. Ends with the lesson's draft build.

The camera is put above the plot through the control port once, so world points can be aimed at; all
editing is input. usage: ux_lesson_house.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import math, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre

e = Ed()
FOV = math.radians(62)
CAM = None


def rects():
    return (e.ui() or {}).get('rects') or {}


def wait_mark(name, tries=60, frames=6):
    # by the clock: at a high frame rate a frame count is gone before the panel has drawn
    end = time.time() + max(2.0, tries * 0.1)
    while True:
        r = rects().get(name)
        if r or time.time() > end:
            return r
        time.sleep(0.1)


def click(name, frames=8):
    r = wait_mark(name, tries=20, frames=4)
    if not r:
        e.check(False, f'«{name}» on screen')
        return False
    e.inp({'move': centre(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
    return True


def lesson():
    return (e.ui() or {}).get('lesson') or {}


def view():
    u = e.ui()
    # already in window pixels
    return list(u['view_rect'])


def px(p):
    """Window point of a world point for the camera set below."""
    pos, (pitch, yaw) = CAM['pos'], CAM['ang']
    pr, yr = math.radians(pitch), math.radians(yaw)
    f = (math.cos(pr) * math.cos(yr), math.cos(pr) * math.sin(yr), -math.sin(pr))
    r = (math.sin(yr), -math.cos(yr), 0.0)
    up = (r[1] * f[2] - r[2] * f[1], r[2] * f[0] - r[0] * f[2], r[0] * f[1] - r[1] * f[0])
    d = [p[i] - pos[i] for i in range(3)]
    xc, yc, zc = (sum(d[i] * v[i] for i in range(3)) for v in (r, up, f))
    v = view()
    w, h = v[2] - v[0], v[3] - v[1]
    t = math.tan(FOV / 2)
    nx, ny = xc / (zc * t * (w / h)), yc / (zc * t)
    return [v[0] + (nx + 1) / 2 * w, v[1] + (1 - ny) / 2 * h]


def drag(a, b, frames=20):
    e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 3}, {'release': 'left'}, frames=10)


def tap(p):
    e.inp({'move': p}, {'wait': 4}, {'move': [p[0] + 1, p[1]]}, {'wait': 2}, {'click': 'left'}, frames=10)


def step_done(k, what, wait=40):
    for _ in range(wait):
        ls = lesson()
        if not ls or (ls.get('step') or 0) > k:
            e.check(True, f'step {k + 1} counts itself: {what}')
            return True
        e.settle(10)
    e.check(False, f'step {k + 1} counts itself: {what} (still on {lesson().get("step")})')
    e.shot(f'lesson_stuck_{k + 1}')
    click('lesson:skip', frames=10)
    return False


NOTES = []
Z = 0.0
e.wait_for = None
e.settle(20)
e.check(click('start:lessons', frames=10), 'start screen has «Обучение»')
e.shot('lesson_picker')
e.check(click('lesson:pick:house', frames=10), 'the house lesson is on the picker')
for _ in range(600):
    if e.call(cmd='status').get('loaded') and lesson():
        break
    time.sleep(0.5)
e.settle(30)
if e.ui().get('tour') is not None:
    e.inp({'key': 'Escape'}, frames=6)
st = e.call(cmd='status')
e.check('урок' in str(st.get('file', '')).lower() or 'urok' in str(st.get('file', '')).lower(), f'the lesson runs on a new map ({st.get("file")})')
e.check(lesson().get('id') == 'house' and lesson().get('step') == 0, f'the lesson starts at step 1 ({lesson()})')
e.call(cmd='camera', pos=[-50, -1000, 1250], ang=[55, 90])
e.settle(20)
CAM = e.call(cmd='camera')
e.shot('lesson_start')

# 1–2: the group and «Комната»
click('group:build')
step_done(0, '«Строить» open')
click('tool:Комната')
step_done(1, '«Комната» in hand')
drag(px([-320, -160, Z]), px([-32, 128, Z]))
step_done(2, 'first room')
info = e.call(cmd='house', op='info') or {}
walls = [p for p in info.get('parts', []) if p.get('kind') == 'wall']
zs = [p['z'][0] for p in walls if isinstance(p.get('z'), list) and p['z']]
if zs:
    Z = min(zs)
print('  ground under the house', Z)
drag(px([-32, -160, Z]), px([224, 128, Z]))
step_done(3, 'second room')
e.shot('lesson_rooms')
# openings on the south walls (y = -160), the door into the first room
click('tool:Проём')
click('build:op:door')
step_done(4, '«Проём» in hand')
tap(px([-176, -160, Z + 60]))
step_done(5, 'a door')
click('build:op:window')
tap(px([96, -160, Z + 80]))
tap(px([-280, -160, Z + 80]))
step_done(6, 'two windows')
e.shot('lesson_openings')
click('tool:Крыша')
tap(px([-176, -16, Z + 140]))
step_done(7, 'first roof')
tap(px([96, -16, Z + 140]))
step_done(8, 'second roof')
e.shot('lesson_roofs')
click('tool:Лестница')
drag(px([-176, -300, Z]), px([-176, -175, Z]))
# a stair dragged to the door rises to its sill by itself; the step counts after a short pause, so wait by the clock
end = time.time() + 6
while (lesson() or {}).get('step') == 9 and time.time() < end:
    time.sleep(0.2)
ls = lesson() or {}
if ls.get('step') == 9:
    e.check(wait_mark('lesson:why', tries=10) is not None, 'a stair past the door: the card says why')
    e.shot('lesson_stair_why')
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    click('lesson:show', frames=20)
    NOTES.append('the stair by hand did not reach the door sill: «Показать» used')
step_done(9, 'a stair to the door')
if not rects().get('tool:Ограда'):
    click('group:more:build', frames=6)
click('tool:Ограда')
drag(px([-420, -420, Z]), px([320, -420, Z]))
step_done(10, 'a fence')
e.shot('lesson_fence')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
# the road: «Земля» → «Лепить» → brush «Тропа», points from beyond the fence to the stair, «Проложить»
e.inp({'key': '3'}, frames=4)
click('tool:Лепить')
click('terrain:brush:path', frames=6)
step_done(11, 'brush «Тропа» in hand')
for q in ([-560, -640], [-380, -540], [-176, -440], [-176, -330]):
    tap(px([q[0], q[1], Z]))
e.shot('lesson_path_points')
click('path:apply', frames=10)
step_done(12, 'the road laid')
e.shot('lesson_path')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
# things from the catalogue
e.inp({'key': '1'}, frames=4)
click('tool:Поставить')
# the catalogue has to offer the stock barrel and table; if it does not, «Показать» places them
e.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'text': 'oildrum'}, frames=20)
e.settle(20)
if wait_mark('model:0', tries=4):
    click('model:0')
    tap(px([-380, -220, Z]))
    tap(px([-380, -150, Z]))
else:
    NOTES.append('the catalogue has no stock barrel (oildrum): «Показать» used')
    u0 = len((e.call(cmd='history') or {}).get('undo', []))
    click('lesson:show', frames=20)
    e.check(len((e.call(cmd='history') or {}).get('undo', [])) > u0, '«Показать» places the barrels')
step_done(13, 'two barrels')
# as the card says: the «Мебель» kind, then the word «стол»
e.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'стол'}, frames=20)
e.check(click('kind:kind_furniture'), 'the card points at «Мебель» and it is on screen')
e.settle(20)
e.shot('lesson_table_search')
if wait_mark('model:0', tries=4):
    click('model:0')
    tap(px([260, -230, Z]))
else:
    NOTES.append('the catalogue has no stock table (furnituretable): «Показать» used')
    click('lesson:show', frames=20)
step_done(14, 'a table')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
e.shot('lesson_things')
e.inp({'key': '4'}, frames=4)
click('tool:Поставить')
tap(px([-120, -230, Z]))
step_done(15, 'a lamp')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
e.inp({'key': '1'}, frames=4)
click('tool:Растения')
# a fresh map has no trees of its own, so the kits are empty; a tree from the catalogue goes on the brush
e.settle(10)
click('foliage:preset:forest')
e.settle(6)
if True:
    # the kit tile is greyed on a map with no trees yet; the catalogue tree is the way that works
    NOTES.append('«Растения» on a new map: kit «Лес» is greyed until a tree is on the map; a catalogue tree is used')
    e.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'tree'}, frames=20)
    e.settle(20)
    if wait_mark('model:0', tries=4):
        click('model:0')
    else:
        NOTES.append('the catalogue has no stock tree either: the foliage step cannot be done on a new map')
a, b = px([-420, 300, Z]), px([320, 300, Z])
e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, *[{'move': [a[0] + (b[0] - a[0]) * k / 24, a[1] + (b[1] - a[1]) * k / 24]} for k in range(25)], {'release': 'left'}, frames=10)
step_done(16, 'trees behind the house')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
e.shot('lesson_foliage')


def ground(x, y):
    h = e.call(cmd='raycast', ground=True, **{'from': [x, y, 30000], 'dir': [0, 0, -1]}) or {}
    return h['point'][2] if h.get('hit') else None


# the result, not the clicks: every part's foot on the ground under it, roofs on wall tops, things not hanging
parts = (e.call(cmd='house', op='info') or {}).get('parts', [])
walls = [p for p in parts if p.get('kind') == 'wall']
for p in parts:
    k = p.get('kind')
    if k in ('wall', 'fence', 'stair'):
        a, b = p['a'], p['b']
        foot = p['bottom'] if k == 'wall' else p['z'][0]
        pts = [a] if k == 'stair' else [a, [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], b]
        gs = [g for g in (ground(*q) for q in pts) if g is not None]
        low = min(gs) if gs else None
        e.check(low is not None and low - 128 <= foot <= low + 40, f'{k} {p.get("ent")} stands on the ground (foot {foot:.0f}, ground {low})')
        if k == 'stair':
            sills = [(w['a'][0] + (w['b'][0] - w['a'][0]) * o['at'] / max(1e-6, ((w['b'][0] - w['a'][0]) ** 2 + (w['b'][1] - w['a'][1]) ** 2) ** 0.5),
                      w['a'][1] + (w['b'][1] - w['a'][1]) * o['at'] / max(1e-6, ((w['b'][0] - w['a'][0]) ** 2 + (w['b'][1] - w['a'][1]) ** 2) ** 0.5),
                      w['base'] + o['z0']) for w in parts if w.get('kind') == 'wall' for o in w.get('ops', []) if o.get('kind') == 'door']
            top = p['z'][2]
            e.check(any(((b[0] - s[0]) ** 2 + (b[1] - s[1]) ** 2) ** 0.5 < 72 and abs(top - s[2]) <= 16 for s in sills),
                    f'stair {p.get("ent")} leads to a door sill (top end {[round(x) for x in b]} at {top:.0f}, doors {[[round(x) for x in s] for s in sills]})')
    elif k == 'roof':
        e.check(any(abs(w['top'] - p['z']) < 2 for w in walls), f'roof {p.get("ent")} sits on wall tops (z {p["z"]:.0f}, tops {sorted({round(w["top"]) for w in walls})})')
for kind, n in (('door', 1), ('window', 2)):
    c = sum(1 for w in walls for o in w.get('ops', []) if o.get('kind') == kind)
    e.check(c >= n, f'{n} {kind} in the walls ({c})')
st = e.call(cmd='list', limit=500) or {}
for t in st.get('entities', st.get('items', [])):
    m, o = (t.get('model') or '').lower(), t.get('origin')
    if o and any(w in m for w in ('oildrum', 'barrel', 'table')):
        g = ground(o[0], o[1])
        e.check(g is not None and abs(o[2] - g) < 24, f'{m.rsplit("/", 1)[-1]} on the ground (z {o[2]:.0f}, ground {g})')
# a low look from the yard at the horizon, where a floating house shows at once
e.call(cmd='camera', pos=[-60, -1400, 70], ang=[2, 90])
e.settle(20)
e.shot('lesson_side_low')
e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
step_done(17, 'saved', wait=80)
click('tool:Собрать', frames=10)
click('build:mode:draft', frames=4)
click('build:go', frames=10)
job = {}
for _ in range(900):
    job = e.call(cmd='compile', op='status').get('job') or {}
    if job and not job.get('running', True):
        break
    time.sleep(1)
print('build:', {x: job.get(x) for x in ('mode', 'exit', 'why')})
e.check(job.get('exit') == 0, f'the lesson map builds ({job.get("exit")})')
step_done(18, 'built', wait=20)
e.shot('lesson_done')
# second way in: «Как пользоваться» (F1) inside the editor opens the same picker and closes itself
e.inp({'key': 'F1'}, frames=10)
e.check(click('help:lessons', frames=10), '«Как пользоваться» has «Обучение»')
e.check(wait_mark('lesson:picker', tries=10) is not None and 'help:lessons' not in rects(), 'it opens the lesson picker in place of the help')
e.shot('lesson_from_help')
e.inp({'key': 'Escape'}, frames=6)
for x in NOTES:
    print('NOTE', x)
sys.exit(1 if e.done() else 0)
