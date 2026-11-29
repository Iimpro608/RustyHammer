"""Simple layout: shots and the one-minute path (place, move, turn, delete) through real input."""
import json, math, socket, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
SHOTS = SB + '/sb3/shots'
sock = socket.create_connection(('127.0.0.1', int(__import__('os').environ.get('WF_PORT', 27735))))
f = sock.makefile('rwb')
n = 0
fails = []


def call(**cmd):
    global n
    n += 1
    cmd['id'] = n
    f.write((json.dumps(cmd) + '\n').encode())
    f.flush()
    r = json.loads(f.readline())
    if not r['ok']:
        raise RuntimeError(f"{cmd.get('cmd')}: {r['error']}")
    return r['result']


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        fails.append(msg)


def settle(frames=3):
    call(cmd='input', steps=[{'wait': frames}])
    while call(cmd='status')['input_pending']:
        time.sleep(0.02)


def inp(*steps, frames=3):
    call(cmd='input', steps=list(steps))
    settle(frames)


def ui():
    return call(cmd='ui')


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def click(name, frames=4):
    r = ui()['rects'].get(name)
    if not r:
        check(False, f'{name} not on screen')
        return False
    inp({'click_at': centre(r)}, frames=frames)
    return True


def shot(name):
    time.sleep(0.4)
    call(cmd='window_shot', path=f'{SHOTS}/s_{name}.png')


while not call(cmd='status').get('loaded'):
    time.sleep(1)
call(cmd='select', clear=True)
call(cmd='camera', pos=[-13350, -420, 260], ang=[25, 45])
inp({'move': [700, 600]}, frames=6)
u = ui()
tools = sorted(k for k in u['rects'] if k.startswith('tool:'))
print('strip:', tools)
# tools sit in groups («Вещи», «Строить», «Земля», «Свет»); a group's row opens beside the strip
groups = sorted(k for k in u['rects'] if k.startswith('group:') and not k.startswith('group:row:'))
print('groups:', groups)
check(set(tools) >= {'tool:Двигать', 'tool:Удалить', 'tool:Отменить', 'tool:Вернуть', 'tool:Сохранить', 'tool:Собрать', 'tool:Ещё'} and 'group:things' in groups and not any(k.startswith('group:row:') for k in u['rects']), 'simple strip: «Двигать», the groups, Delete, Undo/Redo, Save/Build, More')
menus = sorted(k for k in u['rects'] if k.startswith('menu:'))
check(menus == ['menu:Карта сверху', 'menu:Места', 'menu:Слои', 'menu:Файл'], f'top bar menus: {menus}')
shot('empty')

# 1. place: «Вещи» → «Поставить», pick the kind «дерево»… whatever kind is first, then the first model, click the ground
inp({'key': '1'}, frames=4)
click('tool:Поставить')
u = ui()
kinds = [k for k in u['rects'] if k.startswith('kind:')]
print('kinds:', kinds[:12])
check(len(kinds) >= 3, f'kind chips shown: {len(kinds)}')
shot('catalog')
st0 = call(cmd='status')
call(cmd='tool', name='place', model='models/batrexus/gothic/g2/static/nw_misc_skeleton_02.mdl')
inp({'move': [640, 640]}, frames=3)
inp({'click_at': [640, 640]}, frames=6)
st1 = call(cmd='status')
check(st1['counts']['point_entities'] == st0['counts']['point_entities'] + 1, f'placed one: {st0["counts"]["point_entities"]} -> {st1["counts"]["point_entities"]}')
inp({'key': 'Escape'}, frames=3)

# 2. move: «Двигать», drag the new thing by its handles' centre
click('tool:Двигать')
new = call(cmd='list', mine=True, limit=2000)['entities']
new = max(new, key=lambda e: e['id'])
call(cmd='select', ids=[new['id']])
settle(4)
u = ui()
shot('selected')
card = sorted(k for k in u['rects'] if k.startswith('card:'))
check(card == ['card:Заменить', 'card:Копия', 'card:На землю', 'card:Показать', 'card:Удалить'], f'card actions: {card}')
c = u['handles']['centre']
o0 = new['origin']
inp({'move': c}, {'press': 'left'}, {'drag': {'to': [c[0] + 120, c[1] + 30], 'frames': 10}}, frames=2)
shot('dragging')
inp({'release': 'left'}, frames=4)
o1 = [e for e in call(cmd='list', mine=True, limit=2000)['entities'] if e['id'] == new['id']][0]['origin']
check(math.hypot(o1[0] - o0[0], o1[1] - o0[1]) > 20, f'moved: {o0} -> {o1}')

# 3. turn
inp({'key': '1'}, frames=4)
click('tool:Вращать')
settle(3)
h = ui()['handles']
ring = h['ring']
a = None
for p in ring or []:
    inp({'move': p}, frames=2)
    if ui()['handles']['hover'] == 'ring':
        a = p
        break
if a:
    c = h['centre']
    r0 = math.hypot(a[0] - c[0], a[1] - c[1])
    a0 = math.atan2(a[1] - c[1], a[0] - c[0])
    steps = [{'press': 'left'}] + [{'move': [c[0] + math.cos(a0 + k * 0.08) * r0, c[1] + math.sin(a0 + k * 0.08) * r0]} for k in range(1, 9)]
    inp(*steps, frames=2)
    shot('turning')
    inp({'release': 'left'}, frames=4)
y1 = [e for e in call(cmd='list', mine=True, limit=2000)['entities'] if e['id'] == new['id']][0]['angles'][1]
check(a is not None and abs(y1 - new['angles'][1]) > 3, f'turned: {new["angles"][1]} -> {y1}')

# 4. delete with the strip button
click('tool:Удалить', frames=6)
gone = not [e for e in call(cmd='list', mine=True, limit=2000)['entities'] if e['id'] == new['id']]
check(gone, 'deleted with the strip button')

# «Ещё»: open, pin «Линейка», it shows on the strip, unpin (with «Вращать» put down, so the «Вещи» row with
# its own «Линейка» is closed)
inp({'key': 'Escape'}, frames=3)
inp({'key': 'Escape'}, frames=3)
click('tool:Ещё')
u = ui()
check('more:tool.measure' in u['rects'], 'more tools window open')
shot('more')
click('pin:tool.measure')
u = ui()
check('tool:Линейка' in u['rects'], 'pinned «Линейка» on the strip')
shot('pinned')
click('pin:tool.measure')
check('tool:Линейка' not in ui()['rects'], 'unpinned')
inp({'key': 'Escape'}, frames=3)
check('more:tool.measure' not in ui()['rects'], 'Esc closes it')

# switch to full and back
u = ui()
m = u['rects']['mode']
inp({'click_at': [m[2] - 20, (m[1] + m[3]) / 2]}, frames=4)
u = ui()
check('menu:Слои' in u['rects'] and 'group:light' in u['rects'], 'full layout: layers menu and the tool groups')
shot('full')
inp({'key': '4'}, frames=4)
check('group:row:light' in ui()['rects'], 'full: key 4 opens the «Свет» row')
inp({'key': '4'}, frames=4)
check('group:row:light' not in ui()['rects'], 'full: key 4 again closes it')
inp({'click_at': [m[0] + 20, (m[1] + m[3]) / 2]}, frames=4)
check('tool:Выбор' not in ui()['rects'] and 'tool:Двигать' in ui()['rects'], 'back to simple')
print('FAILS:', fails)
