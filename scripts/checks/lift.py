"""«Лифт» and «Подъёмный мост» on a map from «Новая карта», through input.
Lift: a platform beside a ledge becomes a func_door that goes up to the ledge (Toggle, no use or touch), with a
button post at the bottom and one on the ledge, each OnPressed → the lift Toggle; one undo takes all three; its
card shows the travel; the grip at the end of its way is dragged higher (one undo step); the motion plays.
Bridge: a flat block becomes a func_door_rotating hinged across one end on its top edge, turning so its free
end rises; «у того края» moves the hinge; the grip is dragged to another angle.
Save → the file only gains; reopen keeps it; a draft build has the lift, both buttons with their outputs and
the bridge in the BSP.
Usage: lift.py [scale]
Own sandbox scratchpad/sblift, exe from WF_EXE (default housetarget release); deleted when everything passed."""
import difflib, glob, json, math, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
import newmap_bsp as B  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

SB = nmlib.SB
W = nmlib.W = SB + '/sblift'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wflift.exe'
built = os.environ.get('WF_EXE', SB + '/housetarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'lift{int(scale * 100)}'
for d in ('maps', 'lad', 'autosave', 'out', 'edit'):
    shutil.rmtree(f'{W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(built)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)

SF_TOGGLE, SF_USE, SF_TOUCH = 32, 256, 1024
SF_REV, SF_X, SF_Y = 2, 64, 128


def wait(cond, limit=20, step=0.3):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = cond()
        if v:
            return v
        time.sleep(step)
    return None


def px(p):
    return ed.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def click3(p, frames=8):
    ed.inp({'move': px(p)}, {'wait': 4}, {'click': 'left'}, frames=frames)


def drag3(a, b, frames=16):
    ed.inp({'move': px(a)}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': px(b), 'frames': frames}}, {'wait': 4}, {'release': 'left'}, frames=12)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)


def ground_z(x, y):
    r = ed.call(cmd='raycast', ground=True, **{'from': [x, y, 6000]}, dir=[0, 0, -1])
    return r['point'][2] if r.get('hit') else 0


def new_box(lo, hi):
    ed.call(cmd='brush', op='box', lo=lo, hi=hi)
    ids = ed.call(cmd='brush', op='info')['ids']
    ed.key('Escape', frames=4)
    return ids[0]


def head(i):
    return {k: v for k, v in ed.call(cmd='io', op='get', ent=i)['kv']}


def picked():
    return ed.call(cmd='brush', op='info')['ids']


def owner(brush):
    return ed.call(cmd='mech', op='owner', brush=brush)


def links(i):
    try:
        return ed.call(cmd='mech', op='links', ent=i)
    except RuntimeError:
        return {}


def vec(s):
    return [float(x) for x in s.split()]


def cclick(name, frames=8):
    ed.wait_rect(name)
    for _ in range(24):
        rs = ed.rects()
        r, w = rs.get(name), rs.get('card:view')
        if w is None or (r and w[1] + 2 <= r[1] and r[3] <= w[3] - 2):
            break
        up = r is not None and r[1] < w[1] + 2
        ed.inp({'move': [(w[0] + w[2]) / 2, (w[1] + w[3]) / 2]}, {'wheel': 2 if up else -2}, frames=6)
    ed.click(name, frames)


def turn(p, o, axis, deg):
    """mech::turn: Source point p about o on axis (1 X, 2 Y) by deg."""
    s, c = math.sin(math.radians(deg)), math.cos(math.radians(deg))
    d = [p[k] - o[k] for k in range(3)]
    if axis == 1:
        r = [d[0], d[1] * c - d[2] * s, d[1] * s + d[2] * c]
    else:
        r = [d[0] * c + d[2] * s, d[1], -d[0] * s + d[2] * c]
    return [o[k] + r[k] for k in range(3)]


def bridge_deg(k):
    return float(k.get('distance', 90)) * (-1 if int(k.get('spawnflags', 0)) & SF_REV else 1)


def blocks(text):
    out, i, n = [], 0, len(text)
    while i < n:
        m = re.compile(r'\s*([A-Za-z_]+)\s*\{').match(text, i)
        if not m:
            break
        depth, j = 0, m.end() - 1
        while j < n:
            if text[j] == '{':
                depth += 1
            elif text[j] == '}':
                depth -= 1
                if depth == 0:
                    break
            j += 1
        out.append((m.group(1), text[m.start():j + 1]))
        i = j + 1
    return out


def bsp_ents(text):
    return [dict(re.findall(r'"([^"]+)" "([^"]*)"', b)) for b in re.findall(r'\{[^{}]*\}', text)]


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Лифт и мост'}, frames=4)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    path = ed.app().get('map')
    check(bool(path), f'map open: {path}')
    ed.key('Escape')
    if ed.rect('daylight:hint_ok'):
        ed.click('daylight:hint_ok')
    for s in ed.call(cmd='list', **{'class': 'info_player_start'}, limit=10)['entities']:
        ed.call(cmd='move', ids=[s['id']], to=[-600, -600, ground_z(-600, -600) + 8])
    ed.key('Escape')
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'the new map saved before anything was added')
    before = open(path, encoding='utf-8').read()

    g = round(max(ground_z(x, y) for x in (0, 256, 600) for y in (-200, 0, 320)))
    ledge = new_box([0, 64, g - 16], [256, 320, g + 128])
    P = new_box([64, -80, g - 16], [192, 60, g + 8])
    cam([128, -620, g + 150], [10, 90])

    # 1. a platform beside a ledge becomes a lift up to it, with a button at each stop
    click3((128, -80, g))
    check(picked() == [P], f'a click picks the platform: {picked()}')
    check(ed.rect('mech:make:lift') and ed.rect('mech:make:bridge'), 'the card offers «Лифт» and «Подъёмный мост»')
    print(ed.shot('1_offer'))
    cclick('mech:make:lift', frames=10)
    ids = picked()
    o = owner(ids[0]) if ids else {}
    check(o.get('class') == 'func_door', f'«Лифт» makes a func_door of the platform: {o}')
    lift = o.get('id')
    k = head(lift) if lift else {}
    span = (g + 8) - (g - 16) - 2
    check(k.get('rh_mech') == 'lift' and k.get('movedir') == '-90 0 0' and float(k.get('lip', 0)) == span - 120, f'it goes up 120 units, to the ledge top: {k}')
    check(int(k.get('spawnflags', 0)) & (SF_TOGGLE | SF_USE | SF_TOUCH) == SF_TOGGLE and k.get('wait') == '-1', 'Toggle only: not used or touched, stays at a stop')
    name = k.get('targetname')
    inc = links(lift)['incoming'] if lift else []
    check(len(inc) == 2 and all(r['event'] == 'OnPressed' and r['input'] == 'Toggle' for r in inc), f'two buttons send it to the other stop: {inc}')
    check(ed.rect('mech:num:travel') and ed.rect('mech:preview'), 'its card: how high, show')
    print(ed.shot('1_lift'))
    btn = sorted(r['from'] for r in inc)
    ed.key('Escape')
    click3((128, -90, g + 24))
    b1 = picked()
    check(b1 and owner(b1[0]).get('class') == 'func_button' and owner(b1[0]).get('id') in btn, f'the bottom button stands in front of the platform: {b1}')
    cam([128, -300, g + 260], [25, 90])
    click3((128, 70, g + 152))
    b2 = picked()
    check(b2 and owner(b2[0]).get('class') == 'func_button' and owner(b2[0]).get('id') in btn and b2 != b1, f'the top button stands on the ledge: {b2}')
    print(ed.shot('1_top_button'))
    ctrl('z')
    check(lift and not links(lift).get('incoming'), 'one undo takes the lift and its buttons')
    check(owner(P).get('class') != 'func_door', 'the platform is a plain block again')
    ctrl('y')
    cam([128, -620, g + 150], [10, 90])
    ed.key('Escape')
    click3((80, -80, g))
    o = owner(picked()[0]) if picked() else {}
    check(o.get('id') == lift and len(links(lift).get('incoming', [])) == 2, f'redo brings all three back: {o}')

    # 2. the end of its way, dragged higher
    c = [192, -80, g + 8]
    grip = [c[0], c[1], c[2] + 120]
    print(ed.shot('2_grip'))
    drag3(grip, [c[0], c[1], c[2] + 184], frames=20)
    k = head(lift)
    up = span - float(k.get('lip', 0))
    check(abs(up - 184) <= 8, f'dragged, it goes up {up}')
    print(ed.shot('2_dragged'))
    ctrl('z')
    check(span - float(head(lift).get('lip', 0)) == 120, 'one undo puts the way back')
    cclick('mech:preview', frames=2)
    time.sleep(0.6)
    print(ed.shot('2_preview'))

    # 3. a drawbridge: hinged across one end, its free end rises
    Bb = new_box([400, -200, g - 8], [592, -136, g + 8])
    cam([496, -620, g + 120], [10, 90])
    ed.key('Escape')
    click3((496, -200, g))
    check(picked() == [Bb], f'a click picks the flat block: {picked()}')
    cclick('mech:make:bridge', frames=10)
    ids = picked()
    o = owner(ids[0]) if ids else {}
    check(o.get('class') == 'func_door_rotating', f'«Подъёмный мост» makes a func_door_rotating: {o}')
    br = o.get('id')
    k = head(br) if br else {}
    ob = vec(k.get('origin', '0 0 0'))
    check(k.get('rh_mech') == 'bridge' and ob == [400, -168, g + 8] and int(k['spawnflags']) & SF_Y, f'hinged across its end on the top edge: {k}')
    cb = [496, -168, g]
    rise = turn(cb, ob, 2, bridge_deg(k))
    check(rise[2] > cb[2] + 60, f'its free end rises: middle to {rise}')
    check(ed.rect('mech:bridge:end:0') and ed.rect('mech:num:distance'), 'its card: hinge end, angle')
    print(ed.shot('3_bridge'))
    cclick('mech:bridge:end:1', frames=8)
    k = head(br)
    rise = turn(cb, vec(k['origin']), 2, bridge_deg(k))
    check(vec(k['origin']) == [592, -168, g + 8] and rise[2] > cb[2] + 60, f'«у того края»: hinged at the other end, still rising: {k}')
    ctrl('z')
    k = head(br)
    check(vec(k['origin']) == ob, 'one undo puts the hinge back')
    # drag the raised end down to 45°
    g0 = turn(cb, ob, 2, bridge_deg(k))
    g1 = turn(cb, ob, 2, 45 * (1 if bridge_deg(k) > 0 else -1))
    drag3(g0, g1, frames=20)
    k = head(br)
    check(abs(float(k.get('distance', 0)) - 45) <= 5 and turn(cb, ob, 2, bridge_deg(k))[2] > cb[2], f'dragged to about 45°, still rising: {k.get("distance")} {k.get("spawnflags")}')
    print(ed.shot('3_dragged'))
    cclick('mech:preview', frames=2)
    time.sleep(0.8)
    print(ed.shot('3_preview'))

    # 3b. the grip: in place, down, past the horizon, while a target is picked
    ed.key('Escape')
    cam([128, -620, g + 150], [10, 90])
    click3((80, -80, g))
    lip0, n0 = head(lift).get('lip'), len(ed.call(cmd='history')['undo'])
    q = px(grip)
    ed.inp({'move': q}, {'wait': 3}, {'press': 'left'}, {'wait': 6}, {'release': 'left'}, frames=10)
    check(head(lift).get('lip') == lip0 and len(ed.call(cmd='history')['undo']) == n0, f'a press and release on the grip in place keeps the way: {head(lift).get("lip")}')
    drag3(grip, [c[0], c[1], c[2] - 200], frames=20)
    up = span - float(head(lift).get('lip', 0))
    check(up == 8, f'dragged below its bottom, a lift still goes up 8: {up}')
    if len(ed.call(cmd='history')['undo']) > n0:
        ctrl('z')
    ed.inp({'move': q}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [q[0], 50], 'frames': 20}}, {'wait': 3}, {'drag': {'to': [q[0], 8], 'frames': 6}}, {'wait': 3}, {'release': 'left'}, frames=12)
    up = span - float(head(lift).get('lip', 0))
    check(8 <= up < 4000, f'dragged past the horizon, the way stays sane: {up}')
    if len(ed.call(cmd='history')['undo']) > n0:
        ctrl('z')
    check(head(lift).get('lip') == lip0, 'and undo puts it back')
    cclick('mech:add', frames=6)
    click3(grip, frames=10)
    check(head(lift).get('lip') == lip0 and len(ed.call(cmd='history')['undo']) == n0, 'while a target is picked, a click on the grip does not drag it')
    ed.key('Escape', frames=6)
    ed.key('Escape', frames=4)

    # 3c. a part that moves, its grip dragged back against its way: the way turns round, its length stays positive
    mv = new_box([800, -80, g + 100], [864, -72, g + 164])
    ed.call(cmd='mech', op='make', kind='mover', ids=[mv])
    mid = owner(picked()[0])['id']
    cam([832, -560, g + 160], [5, 90])
    corner = [864, -80, g + 164]
    drag3([corner[0], corner[1], corner[2] + 128], [corner[0], corner[1], corner[2] - 48], frames=24)
    k = head(mid)
    check(k.get('movedir') == '90 0 0' and abs(float(k.get('movedistance', 0)) - 48) <= 8, f'func_movelinear dragged back: way down, length positive: {k.get("movedir")} {k.get("movedistance")}')
    print(ed.shot('3c_mover_back'))

    # 3d. a door turning about its own middle still has a grip to drag
    ed.key('Escape')
    sw = new_box([1000, -80, g], [1160, -72, g + 96])
    ed.call(cmd='mech', op='make', kind='swing', ids=[sw])
    sid = owner(picked()[0])['id']
    o = [1080, -76, g + 48]
    ed.call(cmd='io', op='set', ent=sid, kv={'origin': f'{o[0]} {o[1]} {o[2]}', 'distance': '60', 'spawnflags': str(int(head(sid)['spawnflags']) & ~SF_REV)})
    ed.call(cmd='tool', name='select')
    ed.settle(6)
    cam([1080, -520, g + 400], [35, 90])

    def rz(p, deg):
        s, cs = math.sin(math.radians(deg)), math.cos(math.radians(deg))
        d = [p[0] - o[0], p[1] - o[1]]
        return [o[0] + d[0] * cs - d[1] * s, o[1] + d[0] * s + d[1] * cs, p[2]]
    far = [1160, -72, g + 96]
    drag3(rz(far, 60), rz(far, 25), frames=24)
    k = head(sid)
    check(abs(float(k.get('distance', 0)) - 25) <= 5, f'a door turning about its middle: its grip dragged from 60 to 25: {k.get("distance")} {k.get("spawnflags")}')
    print(ed.shot('3d_centre_door'))

    # 3e. a lift under a roof stops a head's height under it, not on the roof
    ed.key('Escape')
    plat = new_box([1200, -80, g - 16], [1328, 60, g + 8])
    new_box([1150, -140, g + 128], [1380, 120, g + 144])
    ed.call(cmd='mech', op='make', kind='lift', ids=[plat])
    l2 = owner(picked()[0])['id']
    t2 = (g + 8) - (g - 16) - 2 - float(head(l2).get('lip', 0))
    check(t2 == 48, f'under a roof at +120 the lift goes up 48, leaving 72 to stand: {t2}')
    ed.key('Escape')
    low = new_box([1200, 200, g - 16], [1328, 340, g + 8])
    new_box([1150, 140, g + 64], [1380, 400, g + 80])
    ok, r = ed.try_call(cmd='mech', op='make', kind='lift', ids=[low])
    check(not ok and 'некуда' in str(r), f'under a ceiling 56 over the platform no lift is made: {r}')

    # 3f. a lift renamed keeps its buttons' names; the next lift and its buttons get names of their own
    ed.call(cmd='io', op='set', ent=l2, kv={'rh_name': 'Подъёмник'})
    ed.key('Escape')
    p3 = new_box([1500, -80, g - 16], [1628, 60, g + 8])
    ed.call(cmd='mech', op='make', kind='lift', ids=[p3])
    l3 = owner(picked()[0])['id']
    ed.key('Escape')
    shown = [head(r['from']).get('rh_name') for x in (lift, l2, l3) for r in links(x).get('incoming', [])]
    check(len(shown) == len(set(shown)) == 6, f'six buttons, six names: {shown} (third lift {head(l3).get("rh_name")})')

    # 4. save: the file only gains; reopen keeps it
    ed.key('Escape')
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
    after = open(path, encoding='utf-8').read()
    skip = ('versioninfo', 'viewsettings', 'cameras', 'cordons', 'cordon')
    bb = [b for n, b in blocks(before) if n not in skip]
    ab = [b for n, b in blocks(after) if n not in skip]
    lost = []
    for b in bb:
        nm = b.split('{', 1)[0].strip()
        cands = [x for x in ab if x.split('{', 1)[0].strip() == nm]
        if not any(all(op[0] in ('equal', 'insert') for op in difflib.SequenceMatcher(None, b.splitlines(), x.splitlines(), autojunk=False).get_opcodes()) for x in cands):
            lost.append(b[:100])
    check(not lost, f'everything of the map before is still there as written: {lost}')
    kb = head(br)
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    check(head(lift).get('rh_mech') == 'lift' and len(links(lift)['incoming']) == 2, 'reopened: the lift and its buttons')
    rb = head(br)
    check(all(rb.get(x) == kb.get(x) for x in ('distance', 'origin', 'spawnflags')), f'reopened: the bridge as dragged, hinge and turn kept: {rb}')
    check(links(br).get('kind') == 'Мост', f'reopened: the bridge is called a bridge: {links(br).get("kind")}')
    cam([496, -620, g + 120], [10, 90])
    ed.key('Escape')
    click3((430, -200, g))
    check(ed.rect('mech:bridge:end:0') is not None, 'reopened: its card is the bridge card')

    # 5. a draft build has them
    ed.click('tool:Собрать', frames=10)
    wait(lambda: ed.rect('build:go'), 20)
    ed.click('build:mode:draft')
    ed.click('build:go', frames=8)
    job, t0 = None, time.time()
    while time.time() - t0 < 300:
        job = ed.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    check(job and job['exit'] == 0 and not job['error'], f'draft build finished: {job and (job.get("exit"), job.get("error"))}')
    bsps = sorted(glob.glob(W + '/out/**/*.bsp', recursive=True), key=os.path.getmtime)
    check(bool(bsps), 'a BSP came out')
    if bsps:
        text = B.lump(open(bsps[-1], 'rb').read(), 0).decode('latin1', errors='replace').replace('\x1b', ',')
        es = bsp_ents(text)
        d = [e for e in es if e.get('classname') == 'func_door' and e.get('targetname') == name]
        check(d and d[0].get('model', '').startswith('*') and float(d[0].get('lip')) == span - 120, f'BSP: the lift with its brush model and lip: {d}')
        bs = [e for e in es if e.get('classname') == 'func_button' and f'{name},Toggle' in e.get('OnPressed', '')]
        check(len(bs) == 2 and all(b.get('model', '').startswith('*') for b in bs), f'BSP: both buttons with OnPressed → the lift Toggle: {bs}')
        r = [e for e in es if e.get('classname') == 'func_door_rotating']
        check(r and r[0].get('model', '').startswith('*') and r[0].get('distance') == kb.get('distance') and int(r[0].get('spawnflags', 0)) == int(kb['spawnflags']) and vec(r[0].get('origin', '0 0 0')) == vec(kb['origin']), f'BSP: the drawbridge with its hinge and turn: {r}')
        if r:
            k2 = {'distance': r[0]['distance'], 'spawnflags': r[0]['spawnflags']}
            check(turn(cb, vec(r[0]['origin']), 2 if int(r[0]['spawnflags']) & SF_Y else 1, bridge_deg(k2))[2] > cb[2], 'BSP: its keys raise the free end')
finally:
    ed.stop()
if not nmlib.FAILS:
    for d in ('maps', 'lad', 'autosave', 'out', 'edit', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
