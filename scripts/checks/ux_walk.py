"""A beginner's first half hour, through input only, in «Простой»: start screen, a place from «Места», five
things placed, one lifted, one hidden and brought back, a hill sculpted and smoothed, a pond, a house, the
light as in the game, day and night, a dark corner checked, save, close, reopen, «Область» build.

The control port only reads state and takes window shots; every change is a click, a drag or a key.
Each stage leaves a shot walk_<n>_<stage>.png. Steps a beginner would stop at are printed as NOTE lines.

usage: ux_walk.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG, WALK_UNTIL — last stage)
"""
import math, os, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre

e = Ed()
UNTIL = int(os.environ.get('WALK_UNTIL', '99'))
notes = []
n_shot = [0]


def note(msg):
    notes.append(msg)
    print('NOTE ' + msg, flush=True)


def shot(name):
    n_shot[0] += 1
    e.shot(f'walk_{n_shot[0]:02d}_{name}')


def rects():
    return (e.ui() or {}).get('rects', {})


def wait_mark(name, tries=60, frames=10):
    for _ in range(tries):
        r = rects().get(name)
        if r:
            return r
        e.settle(frames)
    return None


def click(name, frames=6):
    r = wait_mark(name, tries=10, frames=4)
    if not r:
        e.check(False, f'«{name}» on screen')
        return False
    e.inp({'move': centre(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
    return True


def view():
    v = e.ui()['view_rect']
    z = e.ui().get('zoom') or 1
    return [v[0] * z, v[1] * z, v[2] * z, v[3] * z]


def vp(fx, fy):
    v = view()
    return [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]


PLACED = {}


def placed():
    m = PLACED.get('model')
    return e.call(cmd='list', model=m, limit=5000)['entities'] if m else []


def mine():
    return e.call(cmd='list', mine=True, limit=5000)['entities']


def tool():
    return ((e.ui() or {}).get('tool') or '').lower()


def stage(k):
    return k <= UNTIL


# ---------------------------------------------------------------- 1. start screen, open the map
if stage(1):
    r = wait_mark('start:wf', tries=120, frames=6)
    e.check(r is not None, '1 start screen with the working copy')
    shot('start')
    click('start:wf', frames=10)
    for _ in range(600):
        if e.call(cmd='status').get('loaded'):
            break
        time.sleep(0.5)
    e.settle(30)
    tour = e.ui().get('tour')
    if tour is not None:
        shot('tour')
        note(f'1 the guided tour opens over the map (step {tour}); Esc closes it')
        e.inp({'key': 'Escape'}, frames=6)
    simple = e.call(cmd='settings').get('simple') if isinstance(e.call(cmd='settings'), dict) else None
    shot('opened')

# ---------------------------------------------------------------- 2. a spot from «Места»
if stage(2):
    click('menu:Места', frames=6)
    places = [k for k in rects() if k.startswith('place:')]
    e.check(len(places) > 0, f'2 «Места» lists places ({len(places)})')
    shot('places')
    if places:
        # the last session's camera may already stand at the first place
        want = places[len(places) // 2]
        cam0 = e.call(cmd='camera')
        click(want, frames=20)
        e.settle(20)
        e.check(e.call(cmd='camera') != cam0, f'2 the camera flies to {want}')
        # the open field by the baggage train has room for five things in one view
        if 'place:baggage_o0' in places and want != 'place:baggage_o0':
            click('menu:Места', frames=6)
            click('place:baggage_o0', frames=20)
            e.settle(20)
    shot('place')

# ---------------------------------------------------------------- 3. five things
if stage(3):
    before = len(mine())
    e.inp({'key': '1'}, frames=4)
    shot('things_row')
    click('tool:Поставить', frames=6)
    m = wait_mark('model:0', tries=40, frames=10)
    e.check(m is not None, '3 «Поставить» shows the catalogue')
    shot('catalogue')
    if m:
        click('model:0', frames=6)
        e.check('place' in tool(), f'3 a model from the catalogue takes «Поставить» ({tool()})')
        t = e.ui().get('tool') or ''
        PLACED['model'] = t.split('"')[1].rsplit('/', 1)[-1] if '"' in t else None
        PLACED['before'] = len(placed())
        for k in range(5):
            p = vp(0.3 + 0.1 * k, 0.62 + 0.03 * (k % 2))
            e.inp({'move': p}, {'wait': 3}, {'click': 'left'}, frames=6)
        e.settle(6)
        shot('placed')
        e.inp({'key': 'Escape'}, frames=4)
        after = len(mine())
        e.check(after - before == 5, f'3 five things placed ({after - before})')
        e.check('select' in tool(), f'3 Esc gives «Двигать» back ({tool()})')

# ---------------------------------------------------------------- 4. lift one, hide one and bring it back
if stage(4):
    things = sorted(mine(), key=lambda t: t['id'])[-5:]
    a = things[0]
    # click it: where on screen? the handles of a selection tell; first select by clicking where it was placed
    e.inp({'move': vp(0.3, 0.62)}, {'wait': 3}, {'click': 'left'}, frames=6)
    e.settle(4)
    sel = [t['id'] for t in e.call(cmd='list', selected=True, limit=10)['entities']]
    e.check(len(sel) == 1, f'4 a click picks the thing ({sel})')
    if sel:
        i = sel[0]
        z0 = e.ent(i)['origin'][2]
        h = e.ui().get('handles') or {}
        tips, c, zf = h.get('tips') or [None] * 3, h.get('centre'), h.get('z_from') or 0.22
        if tips[2] and c:
            f = (1 + zf) / 2
            g = [c[0] + (tips[2][0] - c[0]) * f, c[1] + (tips[2][1] - c[1]) * f]
            e.inp({'move': g}, {'wait': 3}, frames=3)
            e.check((e.ui().get('handles') or {}).get('hover') == 'z', '4 the Z arrow lights up under the pointer')
            e.inp({'press': 'left'}, {'drag': {'to': [g[0], g[1] - 120], 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=8)
            e.settle(4)
            dz = e.ent(i)['origin'][2] - z0
            e.check(dz > 40, f'4 lifted by the arrow ({dz:+.0f})')
            shot('lifted')
            e.check(rects().get('lift:tag') is not None, '4 «над землёй» tag by the lifted thing')
        # hide the next one: click, H, then «Вернуть» on the plate
        e.inp({'move': vp(0.4, 0.65)}, {'wait': 3}, {'click': 'left'}, frames=6)
        e.inp({'key': 'h'}, frames=6)
        e.settle(4)
        hid = e.call(cmd='layers').get('hidden', 0)
        e.check(hid == 1, f'4 H hides it ({hid})')
        shot('hidden')
        if click('hidden:plate:back', frames=6):
            e.settle(4)
            e.check(e.call(cmd='layers').get('hidden', 0) == 0, '4 «Вернуть» brings it back')
        e.inp({'key': 'Escape'}, frames=3)

# ---------------------------------------------------------------- 5. a hill, smoothed, and a pond
if stage(5):
    e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=3)
    e.inp({'key': '3'}, frames=4)
    shot('ground_row')
    if click('tool:Рельеф', frames=6):
        e.check('terrain' in tool(), f'5 «Рельеф» taken ({tool()})')
        shot('terrain_card')
        if click('terrain:brush:raise'):
            p = vp(0.55, 0.78)
            e.inp({'move': p}, {'wait': 3}, {'press': 'left'}, *[{'move': [p[0] + 6 * (k % 5), p[1] - 3 * (k % 3)]} for k in range(40)], {'release': 'left'}, frames=8)
            e.settle(6)
            shot('hill')
        if click('terrain:brush:smooth'):
            p = vp(0.55, 0.78)
            e.inp({'move': p}, {'wait': 3}, {'press': 'left'}, *[{'move': [p[0] + 8 * (k % 4) - 12, p[1] + 4 * (k % 3) - 4]} for k in range(30)], {'release': 'left'}, frames=8)
            e.settle(6)
            shot('smoothed')
        hist = [g.get('label') for g in (e.call(cmd='history').get('undo') or [])][-3:]
        print('history:', hist)
        e.check(any('ельеф' in (h or '') or 'емл' in (h or '') for h in hist), f'5 sculpting is in the undo history ({hist})')
    water = [k for k in rects() if 'вод' in k.lower() or 'water' in k.lower()]
    if not water:
        note('5 no way to make a pond: «Вода» is not in this build (terrain water not in main yet)')
    e.inp({'key': 'Escape'}, frames=3)

# ---------------------------------------------------------------- 6. the house
if stage(6):
    e.inp({'key': '2'}, frames=4)
    shot('build_row')
    if not any(k in rects() for k in ('tool:Комната', 'tool:Стена', 'tool:Строить')):
        note('6 no house tools: «Строить» has only «Грани» (house branch not in main yet)')
    e.inp({'key': '2'}, {'key': 'Escape'}, frames=3)

# ---------------------------------------------------------------- 7. light as in the game, day and night, a dark corner
if stage(7):
    e.inp({'key': '4'}, frames=6)
    lm = wait_mark('light:mode', tries=10, frames=4)
    e.check(lm is not None, '7 key 4 shows the light switch')
    if lm:
        w = (lm[2] - lm[0]) / 3
        e.inp({'move': [lm[0] + w * 1.5, (lm[1] + lm[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=10)
        for _ in range(60):
            if (e.call(cmd='status').get('light') or {}).get('mode', '').startswith('Как в игре'):
                break
            e.settle(10)
        mode = (e.call(cmd='status').get('light') or {}).get('mode')
        e.check((mode or '').startswith('Как в игре'), f'7 «Как в игре (быстро)» on ({mode})')
        shot('game_light')
        env0 = e.call(cmd='status').get('env') or {}
        e.inp({'key': 'n'}, frames=8)
        env1 = e.call(cmd='status').get('env') or {}
        if env0.get('night') == env1.get('night'):
            note(f'7 N does not switch day/night while the light is «как в игре» (night locked: {env1})')
        shot('night_key')
        if click('light:check', frames=8):
            shot('light_check')
            if click('light:dark', frames=10):
                d = wait_mark('light:dark:0', tries=20, frames=10)
                e.check(d is not None, '7 «Проверка света» lists dark places')
                if d:
                    cam0 = e.call(cmd='camera')
                    click('light:dark:0', frames=12)
                    e.check(e.call(cmd='camera') != cam0, '7 a dark place takes the camera there')
                    shot('dark_corner')
            click('light:check', frames=6)
        # back to flat light
        lm = rects().get('light:mode')
        if lm:
            e.inp({'move': [lm[0] + w * 0.5, (lm[1] + lm[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=10)

# ---------------------------------------------------------------- 8. save, close, reopen
if stage(8):
    count = len(mine())
    own = sorted((round(t['origin'][0]), round(t['origin'][1]), round(t['origin'][2])) for t in placed())
    st0 = e.call(cmd='status')
    e.check(st0.get('unsaved') is True, f'8 the map has unsaved work before Ctrl+S ({st0.get("unsaved")})')
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    st = st0
    for _ in range(120):
        st = e.call(cmd='status')
        if st.get('unsaved') is False and not st.get('busy'):
            break
        e.settle(10)
    e.check(st.get('unsaved') is False and not st.get('busy'), f'8 Ctrl+S saves (unsaved {st.get("unsaved")}, busy {st.get("busy")})')
    e.check(not st.get('unrecorded'), f'8 the edits are recorded ({st.get("unrecorded")})')
    told = (e.ui() or {}).get('toast') or ''
    e.check('Сохранено' in str(told) and 'добавлено 5' in str(told), f'8 the notice tells what was recorded ({told})')
    shot('saved')

    def reopen(how):
        click('menu:Файл', frames=6)
        if not click('file:file.close', frames=20):
            return False
        e.check(wait_mark('start:wf', tries=60, frames=10) is not None, f'8 closing goes to the start screen ({how})')
        shot(f'closed_{how}')
        recent = [k for k in rects() if k.startswith('recent:')]
        click(recent[0] if how == 'recent' and recent else 'start:wf', frames=10)
        for _ in range(600):
            if e.call(cmd='status').get('loaded'):
                break
            time.sleep(0.5)
        e.settle(30)
        return True

    # the file as saved, then the working copy rebuilt from the generator base and the edits journal
    for how in ('recent', 'journal'):
        if not reopen(how):
            break
        back = sorted((round(t['origin'][0]), round(t['origin'][1]), round(t['origin'][2])) for t in placed())
        e.check(back == own, f'8 the placed things are there after reopening from {how} ({len(back)} of {len(own)})')
        if back != own:
            print('  saved :', own)
            print('  reopen:', back)
        if how == 'recent' and len(mine()) != count:
            note(f'8 «Мои правки» counts {len(mine())} after reopening, {count} before: the mark of own edits is not kept')
        shot(f'reopened_{how}')

# ---------------------------------------------------------------- 9. «Область» build
if stage(9):
    click('tool:Собрать', frames=10)
    shot('build_dialog')
    if click('build:mode:area', frames=6):
        shot('build_area')
        e.check(not e.call(cmd='compile', op='status').get('install'), '9 «Положить в игру» is off by default')
        if not e.call(cmd='compile', op='status').get('install') and click('build:go', frames=10):
            job = {}
            for k in range(900):
                job = e.call(cmd='compile', op='status').get('job') or {}
                if job and not job.get('running', True):
                    break
                if k == 20:
                    shot('build_running')
                time.sleep(1)
            print('build:', {x: job.get(x) for x in ('mode', 'exit', 'why', 'current', 'done')})
            e.check(job.get('exit') == 0, f'9 «Область» build finishes ({job.get("exit")}, {job.get("why")})')
            e.settle(10)
            shot('build_done')

print('NOTES:', len(notes))
for n in notes:
    print('  - ' + n)
sys.exit(1 if e.done() else 0)
