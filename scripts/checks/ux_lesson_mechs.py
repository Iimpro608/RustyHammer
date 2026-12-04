"""«Обучение» → «Двери, кнопки и верёвка» by real input, part by part, each result read back from the map:
1 «Дверь и кнопка» — the tall block becomes a sliding door, the small one a button that opens it;
2 «Счёт нажатий, две створки, верёвка» — one counter opening at 3 («Назад»/«Показать»), two leaves of a double door
  under one name, a rope from pole top to pole top;
after the end card the map is saved and built: in the BSP a button's OnPressed opens the door of part 1.

usage: ux_lesson_mechs.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import glob, math, os, re, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson
import newmap_bsp as B

L = Lesson('mechs')
e = L.e
L.start()


def of(cls):
    return (e.call(cmd='list', **{'class': cls}) or {}).get('entities') or []


def kv(i):
    return dict((e.call(cmd='io', op='get', ent=i) or {}).get('kv') or [])


# ---------------------------------------------------------------- 1 door and button
L.part(0, 1, 2, 'Дверь и кнопка')
Z = L.ground(0, 0)
L.aim([152, -520, Z + 200], [15, 90])
L.tap_w([192, -8, Z + 60])
L.done(0, 'the tall block picked')
L.click('mech:make:slide', frames=10)
L.done(1, 'the block is a sliding door')
L.tap_w([96, -8, Z + 48])
e.settle(10)
L.click('mech:make:button', frames=10)
L.done(2, 'the small block is a button')
L.click('mech:add', frames=6)
L.tap_w([192, -8, Z + 30])
L.click('mech:act:Open', frames=10)
L.done(3, 'the button opens the door')
e.shot('mechs_link')

# ---------------------------------------------------------------- 2 counter, double door, rope
OY = 650
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.part(4, 2, 2, 'Счёт нажатий, две створки, верёвка')
Z = L.ground(0, OY)
L.aim([0, OY - 560, Z + 220], [12, 90])
e.shot('mechs_part2')


def counted():
    cs = of('math_counter')
    return len(cs) == 1 and str(kv(cs[0]['id']).get('max')) in ('3', '3.0')


L.tap_w([192, OY - 8, Z + 48])
L.done(4, 'the door picked')
L.click('mech:count:times', frames=10)
L.tap_w([96, OY - 8, Z + 48])
L.done(5, 'the door counts the presses')
e.check(counted(), f'one counter, opening at 3 ({[kv(c["id"]).get("max") for c in of("math_counter")]})')
L.back_show(5, 'По счёту', test=counted, what='the counter')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.aim([0, OY - 560, Z + 220], [12, 90])
L.tap_w([-160, OY - 8, Z + 56])
L.done(6, 'the wide block picked')
L.click('mech:make:double', frames=10)
L.done(7, 'a double door')
owners = [e.call(cmd='mech', op='owner', brush=b) or {} for b in (e.call(cmd='brush', op='info') or {}).get('ids') or []]
leaves = {o['id']: o for o in owners if o.get('id') and o.get('class') == 'func_door_rotating'}
names = {kv(i).get('targetname') for i in leaves}
e.check(len(leaves) == 2 and len(names) == 1 and None not in names, f'two leaves under one name ({len(leaves)}, {names})')
e.shot('mechs_double')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.click('group:game', frames=6)
L.click('thing:find', frames=4)
e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'верёвка'}, frames=8)
L.click('thing:kind:rope', frames=8)
L.done(8, 'the rope in hand')
L.aim([96, OY - 360, Z + 300], [18, 90])
for x in (-32, 224):
    L.tap_w([x, OY + 208, Z + 160])
    e.settle(6)
L.done(9, 'a rope between the poles')
ropes = (e.call(cmd='mech', op='ropes') or {}).get('ropes') or []
ends = ropes[0].get('points') if ropes else []
ok = bool(ends) and math.hypot(ends[0][0] + 32, ends[0][1] - OY - 208) < 24 and math.hypot(ends[-1][0] - 224, ends[-1][1] - OY - 208) < 24 and all(abs(p[2] - Z - 160) < 24 for p in (ends[0], ends[-1]))
e.check(ok, f'the rope runs from pole top to pole top ({ends})')
e.shot('mechs_rope')
L.end_card(nxt='mapgame')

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
    doors = {x.get('targetname') for x in ents if x.get('classname') == 'func_door' and x.get('model', '').startswith('*')}
    links = [(x.get('OnPressed') or '').split(',') for x in ents if x.get('classname') == 'func_button' and x.get('model', '').startswith('*')]
    e.check(any(len(t) > 1 and t[1] == 'Open' and t[0] in doors for t in links), f'BSP: a button whose OnPressed opens a door ({doors}, {links})')
else:
    e.check(False, f'a BSP in {out}')
sys.exit(L.finish())
