"""«Свет» walked as a beginner on a new map: a whole house, each of the four lamp kinds where a person puts it
(lantern on the floor, torch on the inner wall, window light beside a window, street lamp in the yard), the
sliders, «Осветить», the three light modes, undo/redo, save → reopen, a draft build and the baked view.
Judged by the result: every lamp stands in open air of the room or yard (not in a wall, the floor, the roof
or above a roofless spot), the room is brighter with its lamps than without them in the fast view, and the
baked view after the build agrees with the fast preview inside the room.
Usage: light_walk.py [scale] [day|night]. Own sandbox scratchpad/sblw, exe from WF_EXE (default lighttarget)."""
import json, os, shutil, sys, time

import numpy as np
from PIL import Image

sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from nmlib import Ed, check, finish

SB = nmlib.SB
nmlib.W = SB + '/sblw'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wflw.exe'
built = os.environ.get('WF_EXE', SB + '/lighttarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
when = sys.argv[2] if len(sys.argv) > 2 else 'night'
tag = f'lw{when[0]}{int(scale * 10)}'
W = nmlib.W
shutil.rmtree(nmlib.MAPS, ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
nmlib.install_copy(built)
os.makedirs(W, exist_ok=True)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)

# the medium one-room house at the origin: inner floor box, floor top 20, ceiling bottom 151, walls 12 thick
ROOM = dict(x=(-186, 186), y=(-122, 122), z=(20, 151))
INSIDE_CAM = dict(pos=[0, -110, 100], ang=[12, 90])
LOW_CAM = dict(pos=[0, -110, 60], ang=[-4, 90])
YARD_CAM = dict(pos=[0, -900, 260], ang=[14, 90])


def st():
    return ed.call(cmd='status')


def lights():
    r = ed.call(cmd='list', query='light', limit=500)
    return [x for x in r.get('entities', []) if x['class'] in ('light', 'light_spot')]


def wait(cond, limit=60, step=0.5):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = cond()
        if v:
            return v
        time.sleep(step)
    return None


def px(p):
    return ed.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def cam(c):
    ed.call(cmd='camera', **c)
    ed.settle(6)
    time.sleep(0.5)


def quiet():
    wait(lambda: not st()['light'].get('busy'), 120)
    time.sleep(1.5)


def lum(path):
    """Mean brightness of the middle of the view in a shot, 0..255."""
    v = ed.ui()['view_rect']
    a = np.asarray(Image.open(path).convert('L'), dtype=np.float32)
    x0, y0, x1, y1 = [int(round(c)) for c in v]
    w, h = x1 - x0, y1 - y0
    return float(a[y0 + h // 4: y1 - h // 4, x0 + w // 4: x1 - w // 4].mean())


def mode(k):
    if not ed.rect('light:mode'):
        ed.click('group:light', frames=6)
    q = ed.wait_rect('light:mode')
    w = (q[2] - q[0]) / 3
    ed.click_at(q[0] + w * (k + 0.5), (q[1] + q[3]) / 2, frames=8)
    quiet()


# the outer faces of the house's walls and the top of its roof ridge
HOUSE = dict(x=(-198, 198), y=(-134, 134), z=(0, 330))


def ground_under(o):
    h = ed.call(cmd='raycast', **{'from': [o[0], o[1], o[2] + 1]}, dir=[0, 0, -1], ground=True)
    return h['point'][2] if h.get('hit') else None


def open_air(l, inside=None):
    """Where a person would put the lamp: in the room's open air at least 4 units from its walls, floor and
    ceiling; or outdoors, off the house and 4 to 400 units over the ground. The house is known from its
    parts, the ground from a ray that sees only the ground (a lamp's own marker would stop any other ray)."""
    o = l['origin']
    in_room = all(ROOM[a][0] + 4 <= o[i] <= ROOM[a][1] - 4 for i, a in enumerate('xyz'))
    in_house = all(HOUSE[a][0] <= o[i] <= HOUSE[a][1] for i, a in enumerate('xyz'))
    g = ground_under(o)
    out = not in_house and g is not None and 4 <= o[2] - g <= 400
    where = {'in_room': in_room, 'in_house_box': in_house, 'over_ground': None if g is None else round(o[2] - g)}
    if inside is True:
        return in_room, where
    if inside is False:
        return out, where
    return in_room or out, where


COVERED = []


def seen(at):
    v = ed.ui()['view_rect']
    q = px(at)
    bars = [r for n, r in ed.rects().items() if n in ('light:bar', 'group:row:light')]
    under = any(r[0] <= q[0] <= r[2] and r[1] <= q[1] <= r[3] for r in bars)
    return v[0] + 8 <= q[0] <= v[2] - 8 and v[1] + 8 <= q[1] <= v[3] - 8 and not under


def put(kind, spots, inside, what, turn=None):
    """A person clicks the first of `spots` they can see and reach: inside the view and not under a bar;
    with none, they turn the camera to `turn` and look again."""
    ed.click(f'lamp:kind:{kind}')
    if turn and not any(seen(at) for at in spots):
        COVERED.append((what, 'every spot hidden', f'camera turned to {turn}'))
        cam(turn)
    v = ed.ui()['view_rect']
    bars = [r for n, r in ed.rects().items() if n in ('light:bar', 'group:row:light')]
    at_px = None
    for i, at in enumerate(spots):
        q = px(at)
        under = any(r[0] <= q[0] <= r[2] and r[1] <= q[1] <= r[3] for r in bars)
        if v[0] + 8 <= q[0] <= v[2] - 8 and v[1] + 8 <= q[1] <= v[3] - 8 and not under:
            at_px = q
            break
        COVERED.append((what, at, 'under the light bar' if under else 'outside the view'))
    check(at_px is not None, f'{what}: a spot to click is in view and not under the light bar')
    if at_px is None:
        return None
    n0 = len(lights())
    ids0 = {x['id'] for x in lights()}
    ed.inp({'move': at_px}, {'wait': 6}, {'click': 'left'}, frames=10)
    got = wait(lambda: (lambda x: x if len(x) == n0 + 1 else None)(lights()), 10)
    new = [x for x in (got or []) if x['id'] not in ids0]
    print(ed.shot(f'put_{kind}_{len(ids0)}'))
    check(bool(new), f'{what}: one click puts one {kind} down')
    if not new:
        return None
    ok, d = open_air(new[0], inside)
    check(ok, f'{what}: {kind} at {[round(c) for c in new[0]["origin"]]} stands in open air {"inside the room" if inside else "in the yard"}: rays {d}')
    return new[0]


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click(f'newmap:time:{when}')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    path = ed.app().get('map')
    ed.key('Escape')
    # the note on a dark map sits over the view; a person reads it and presses «Понятно» before clicking there
    if 'daylight:hint_ok' in ed.rects():
        COVERED.append(('the note «Карта открыта тёмной»', 'over the view', 'pressed «Понятно»'))
        ed.click('daylight:hint_ok')
        check(wait(lambda: 'daylight:hint_ok' not in ed.rects(), 5), 'the dark-map note goes away on «Понятно»')
    cam(dict(pos=[0, -1700, 1300], ang=[42, 90]))

    # 1. a whole house: medium, one room
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Дом целиком')
    ed.click('build:house_size:m')
    ed.click('build:house_rooms:1')
    ed.inp({'move': px((0, 0, 0))}, {'wait': 6}, {'click': 'left'}, frames=12)
    time.sleep(1)
    floors = [p for p in ed.call(cmd='house', op='info')['parts'] if p['kind'] == 'floor']
    check(len(floors) == 1 and floors[0]['z'] == [16.0, 20.0], f'the house stands with its floor at 20: {[f["z"] for f in floors]}')
    ed.key('Escape')
    ed.key('Escape')

    # 2. the room before any lamp, in the fast view
    cam(INSIDE_CAM)
    ed.click('group:light', frames=6)
    mode(1)
    dark = lum(ed.shot('room_none_fast'))

    # 3. the four kinds where a person puts them
    ed.click('tool:Поставить', frames=6)
    check(ed.ui().get('tool') == 'Light', f'light tool on: {ed.ui().get("tool")}')
    print(ed.shot('card'))
    lan = put('lantern', [(60, 40, 20), (20, 20, 20), (0, 0, 20)], True, 'lantern on the floor')
    tor = put('torch', [(-140, 122, 50), (-60, 122, 40), (-100, 122, 30)], True, 'torch on the north wall, inside', turn=LOW_CAM)
    win = put('window', [(-50, 122, 80), (-40, 122, 60), (40, 122, 60)], True, 'window light beside the north window', turn=LOW_CAM)
    if win:
        check(win['class'] == 'light_spot', f'window light is a spot: {win["class"]}')
    # brighter, warmer lantern through the sliders, put by the door
    r = ed.rect('lamp:power')
    ed.click('lamp:kind:lantern')
    ed.inp({'move': [r[0] + 70 * scale, (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=4)
    cam(INSIDE_CAM)
    lan2 = put('lantern', [(-120, 10, 20), (-60, 0, 20), (-40, -20, 20)], True, 'brighter lantern in the left half')
    quiet()
    lit = lum(ed.shot('room_lit_fast'))
    check(lit > dark * 1.3 + 4, f'the room is brighter with its lamps in the fast view: {dark:.1f} -> {lit:.1f}')

    # 4. the yard: a street lamp in front of the door, a torch by the path
    cam(YARD_CAM)
    st_l = put('street', [(0, -380, 0), (-60, -420, 0), (60, -500, 0)], False, 'street lamp in the yard')
    put('torch', [(120, -260, 0), (90, -300, 0), (40, -330, 0)], False, 'torch in the yard')
    quiet()
    print(ed.shot('yard_fast'))

    # 5. undo / redo of the last lamp
    n = len(lights())
    ed.key('Escape')
    ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
    check(wait(lambda: len(lights()) == n - 1, 5), f'Ctrl+Z takes the last lamp back: {n} -> {len(lights())}')
    ed.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=8)
    check(wait(lambda: len(lights()) == n, 5), f'Ctrl+Y brings it back: {len(lights())}')

    # 6. «Осветить» from «Проверка света»
    ed.click('light:check', frames=8)
    if ed.rect('light:dark'):
        ed.click('light:dark', frames=8)
    d = wait(lambda: (lambda c: c if not c.get('dark_busy') else None)(st()['light_check']), 300)
    print(ed.shot('check'))
    spots = (d or {}).get('dark', {}).get('spots', []) if isinstance((d or {}).get('dark'), dict) else []
    if ed.rect('light:fix:0'):
        before = len(lights())
        ed.click('light:fix:0', frames=8)
        got = wait(lambda: (lambda x: x if len(x) == before + 1 else None)(lights()), 10)
        check(bool(got), f'«Осветить» puts a lamp: {before} -> {len(lights())}')
        if got:
            new = max(got, key=lambda x: x['id'])
            ok, dd = open_air(new)
            check(ok, f'the «Осветить» lamp at {[round(c) for c in new["origin"]]} is in open air: {dd}')
    else:
        print(f'  no dark place offered ({len(spots)} spots)')
    if ed.rect('light:check'):
        ed.click('light:check', frames=6)

    # 7. the three modes inside the room
    cam(INSIDE_CAM)
    for k, name in ((0, 'flat'), (2, 'baked_before_build'), (1, 'fast')):
        mode(k)
        print(ed.shot(f'room_{name}'))
    fast = lum(ed.shot('room_fast'))

    # 8. save, reopen, draft build, baked view against the fast preview
    want = len(lights())
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    wait(lambda: st().get('unsaved') is False, 30, 0.3)
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    check(len(lights()) == want, f'reopened: {len(lights())} lamps, saved {want}')
    ed.click('tool:Собрать', frames=10)
    ed.click('build:mode:draft', frames=4)
    ed.click('build:go', frames=10)
    job = {}
    t0 = time.time()
    while time.time() - t0 < 900:
        job = ed.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running', True):
            break
        time.sleep(1)
    check(job.get('exit') == 0, f'the draft build exits 0: {({k: job.get(k) for k in ("mode", "exit", "why")})}')
    ed.key('Escape')
    if ed.rect('job:close'):
        COVERED.append(('the finished build window', 'Escape left it open over the view', 'pressed «Закрыть»'))
        ed.click('job:close', frames=4)
    check(wait(lambda: not ed.rect('job:close'), 5), 'the build window is closed before the baked view is judged')
    cam(INSIDE_CAM)
    if not ed.rect('light:mode'):
        ed.click('group:light', frames=6)
    mode(2)
    got = wait(lambda: st()['light'].get('bsp'), 60)
    quiet()
    check(bool(got) and not st()['light'].get('error'), f'the baked view shows this build: bsp {got}, note {st()["light"].get("error")!r}')
    baked = lum(ed.shot('room_baked_after_build'))
    check(0.5 <= (baked + 1) / (fast + 1) <= 2.0, f'the baked room after the build agrees with the fast preview: fast {fast:.1f}, baked {baked:.1f}')
    mode(1)
    print(ed.shot('room_fast_after_build'))
    for c in COVERED:
        print(f'  skipped spot: {c}')
finally:
    ed.stop()
finish()
