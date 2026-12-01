"""«Приставная лестница» on a map from «Новая карта», through input: the block card's «Приставить лестницу…»
opens the tool, a drag up a platform's side puts a func_useableladder with its two step-off points, a hand off
the wall, ending on the platform's top; one undo takes all three, redo brings them back; the «Строить» card's
chip opens the same tool; a ladder up a thin wall warns that there is no floor on top, one through a hanging
block warns that the path is blocked, and its card says so; a ladder moved takes its points and step-offs
along; a click on a ladder model fits the path to it; «Убрать лестницу» takes the step-offs too; save → the
file only gains; reopen keeps the keys; a draft build has the ladders in the BSP.
Usage: ladder.py [scale]
Own sandbox scratchpad/sbladder, exe from WF_EXE (default housetarget release); deleted when everything passed."""
import difflib, glob, json, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
import newmap_bsp as B  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

SB = nmlib.SB
W = nmlib.W = SB + '/sbladder'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfladder.exe'
built = os.environ.get('WF_EXE', SB + '/housetarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'lad{int(scale * 100)}'
for d in ('maps', 'lad', 'autosave', 'out', 'edit'):
    shutil.rmtree(f'{W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(built)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)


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
    pa, pb = px(a), px(b)
    ed.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': frames}}, {'wait': 4}, {'release': 'left'}, frames=12)


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)


def ents(cls):
    return ed.call(cmd='list', **{'class': cls}, limit=100)['entities']


def kv(i):
    h = ed.call(cmd='io', op='get', ent=i)
    return {k: v for k, v in h['kv']}


def vec(s):
    return [float(x) for x in s.split()]


def ground_z(x, y):
    r = ed.call(cmd='raycast', ground=True, **{'from': [x, y, 6000]}, dir=[0, 0, -1])
    return r['point'][2] if r.get('hit') else 0


def new_box(lo, hi):
    ed.call(cmd='brush', op='box', lo=lo, hi=hi)
    ids = ed.call(cmd='brush', op='info')['ids']
    ed.key('Escape', frames=4)
    return ids[0]


def cclick(name, frames=8):
    """A card button, scrolled into view first: the card is taller than the window at a large scale."""
    ed.wait_rect(name)
    for _ in range(24):
        rs = ed.rects()
        r, w = rs.get(name), rs.get('card:view')
        if w is None or (r and w[1] + 2 <= r[1] and r[3] <= w[3] - 2):
            break
        up = r is not None and r[1] < w[1] + 2
        ed.inp({'move': [(w[0] + w[2]) / 2, (w[1] + w[3]) / 2]}, {'wheel': 2 if up else -2}, frames=6)
    ed.click(name, frames)


def tool():
    return ed.ui().get('tool')


def ladder_report():
    return (ed.ui() or {}).get('ladder')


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


def dismounts_of(name):
    return [d for d in ents('info_ladder_dismount') if kv(d['id']).get('target') == name]


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Лестницы'}, frames=4)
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

    g = round(max(ground_z(x, y) for x in (0, 128, 300, 428, 500, 628) for y in (-64, 0, 128)))
    # a platform, a thin wall and a second platform with a block hanging in front of it, all on the ground
    P = new_box([0, 0, g - 16], [128, 128, g + 128])
    Wl = new_box([300, 0, g - 16], [428, 16, g + 160])
    Q = new_box([500, 0, g - 16], [628, 128, g + 128])
    X = new_box([540, -40, g + 48], [590, -8, g + 80])
    cam([300, -620, g + 160], [8, 90])

    # 1. the block card offers the ladder; the drag puts it down
    click3((64, 0, g + 64))
    check(ed.call(cmd='brush', op='info')['ids'] == [P], 'a click picks the platform')
    check(ed.rect('mech:ladder') is not None, 'the block card offers «Приставить лестницу…»')
    print(ed.shot('1_offer'))
    cclick('mech:ladder', frames=8)
    check(wait(lambda: tool() == 'Лестница' or (ladder_report() is not None), 10), f'the ladder tool is on: {tool()}')
    print(ed.shot('1_tool_card'))
    pa, pb = px((64, 0, g + 4)), px((64, 0, g + 124))
    ed.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 16}}, {'wait': 6}, frames=8)
    rep = ladder_report() or {}
    plan = rep.get('plan') or {}
    check(rep.get('dragging') and plan.get('point1') and abs(plan['point1'][2] - (g + 128)) < 0.5, f'while dragging the ghost ends on the top: {plan}')
    print(ed.shot('1_dragging'))
    ed.inp({'release': 'left'}, frames=12)
    ls = ents('func_useableladder')
    check(len(ls) == 1, f'one ladder: {ls}')
    L1 = ls[0]['id'] if ls else None
    k = kv(L1) if L1 else {}
    check(k.get('point0') == f'64 -17 {g}' and k.get('point1') == f'64 -17 {g + 128}', f'the path stands a hand off the wall, floor to top: {k}')
    check(k.get('origin') == k.get('point0') and k.get('StartDisabled') == '0' and k.get('targetname'), f'its keys: {k}')
    name1 = k.get('targetname')
    ds = dismounts_of(name1)
    at = sorted(d['origin'] for d in ds)
    want = sorted([[64, -49, g], [64, 24, g + 128]])
    check(len(ds) == 2 and all(all(abs(a - b) < 0.5 for a, b in zip(x, y)) for x, y in zip(at, want)), f'step-offs in front at the bottom and on the top: {at}')
    p1 = ed.call(cmd='mech', op='ladder_plan', ent=L1)
    check(not p1['warns'], f'no problems: {p1["warns"]}')
    print(ed.shot('1_ladder'))

    # 2. one undo takes all three, redo brings them
    ctrl('z')
    check(not ents('func_useableladder') and not ents('info_ladder_dismount'), 'one undo takes the ladder and its step-offs')
    ctrl('y')
    check(len(ents('func_useableladder')) == 1 and len(ents('info_ladder_dismount')) == 2, 'redo brings all three back')

    # 3. the «Строить» card's chip opens the same tool; a thin wall has nothing to step onto
    ed.key('Escape')
    ed.call(cmd='tool', name='select')
    if not ed.rect('tool:Стена'):
        ed.click('group:build', frames=6)
    ed.click('tool:Стена', frames=6)
    check(ed.rect('build:ladder') is not None, 'the «Строить» card has «Приставная лестница»')
    ed.click('build:ladder', frames=8)
    check(wait(lambda: ladder_report() is not None, 10), 'it opens the ladder tool')
    time.sleep(1.0)
    cam([300, -620, g + 160], [8, 90])
    drag3((364, 0, g + 4), (364, 0, g + 156))
    l2 = [x for x in ents('func_useableladder') if x['id'] != L1]
    check(len(l2) == 1, f'a second ladder: {l2}')
    L2 = l2[0]['id'] if l2 else None
    k2 = kv(L2) if L2 else {}
    check(k2.get('point1') == f'364 -17 {g + 160}', f'up the thin wall to its top: {k2}')
    w2 = ed.call(cmd='mech', op='ladder_plan', ent=L2)['warns'] if L2 else []
    check(any('не на что сойти' in w for w in w2), f'warned: nothing to step onto at the top: {w2}')
    check(len(dismounts_of(k2.get('targetname'))) == 1, 'only the bottom step-off where there is no floor')

    # 4. through a hanging block: warned while dragging and on the card
    cam([564, -620, g + 160], [8, 90])
    pa, pb = px((564, 0, g + 4)), px((564, 0, g + 124))
    ed.inp({'move': pa}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': pb, 'frames': 16}}, {'wait': 6}, frames=8)
    plan = (ladder_report() or {}).get('plan') or {}
    check(any('сквозь блок' in w for w in plan.get('warns', [])), f'the ghost warns of the block in the way: {plan.get("warns")}')
    print(ed.shot('4_blocked_drag'))
    ed.inp({'release': 'left'}, frames=12)
    l3 = [x for x in ents('func_useableladder') if x['id'] not in (L1, L2)]
    L3 = l3[0]['id'] if l3 else None
    check(L3 is not None, 'the blocked ladder is still put down')
    cam([300, -620, g + 160], [8, 90])
    # a right press drops a drag
    ed.inp({'move': px((100, 0, g + 4))}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': px((100, 0, g + 120)), 'frames': 10}}, {'wait': 3},
           {'click': 'right'}, {'wait': 3}, {'release': 'left'}, frames=12)
    check(len(ents('func_useableladder')) == 3, 'a right press drops the drag')
    ed.key('Escape', frames=6)
    ed.call(cmd='tool', name='select')
    ed.call(cmd='select', ids=[L3])
    ed.settle(10)
    check(ed.rect('ladder:warn') is not None, 'the blocked ladder\'s card shows the problem')
    print(ed.shot('4_blocked_card'))
    ed.call(cmd='select', ids=[L1])
    ed.settle(10)
    check(ed.rect('ladder:ok') is not None and ed.rect('ladder:remove') is not None, 'the good ladder\'s card: checked, «Убрать лестницу»')
    print(ed.shot('4_good_card'))

    # 5. moved: points and step-offs follow
    ed.call(cmd='move', ids=[L1], to=[96, -17, g])
    k = kv(L1)
    at = sorted(d['origin'] for d in dismounts_of(name1))
    check(k.get('point0') == f'96 -17 {g}' and k.get('point1') == f'96 -17 {g + 128}', f'the path moved with it: {k}')
    check(at == sorted([[96, -49, g], [96, 24, g + 128]]), f'the step-offs moved with it: {at}')
    ctrl('z')
    check(kv(L1).get('point0') == f'64 -17 {g}', 'one undo puts the path back')

    # 5b. Ctrl+D: the copy is a ladder of its own, with its own step-offs
    ed.call(cmd='select', ids=[L1])
    ed.settle(4)
    ctrl('d')
    ladders = ents('func_useableladder')
    cp = [x for x in ladders if x['id'] not in (L1, L2, L3)]
    check(len(cp) == 1, f'Ctrl+D copies the ladder: {cp}')
    if cp:
        kc = kv(cp[0]['id'])
        o = vec(kc['origin'])
        check(vec(kc['point0']) == o and vec(kc['point1']) == [o[0], o[1], o[2] + 128], f'its path went with it: {kc}')
        check(kc.get('targetname') not in (None, '', name1), f'it has a name of its own: {kc.get("targetname")}')
        dc = dismounts_of(kc.get('targetname'))
        check(len(dc) == 2 and len(dismounts_of(name1)) == 2, f'its own two step-offs, the original keeps its two: {dc}')
        ctrl('z')
        check(len(ents('func_useableladder')) == 3 and not dismounts_of(kc.get('targetname')), 'one undo takes the copy and its step-offs')

    # 6. a click on a ladder model fits the path to it
    model = None
    for m in ('models/props_c17/metalladder001.mdl', 'models/props_c17/metalladder002.mdl', 'models/props/cs_militia/ladderwood.mdl'):
        ok, r = ed.try_call(cmd='place', model=m, pos=[800, -8, g], angles=[0, 90, 0], ground=False)
        if ok:
            model = m
            break
    check(model is not None, f'a ladder model to fit to: {model}')
    if model:
        ed.key('Escape')
        ed.call(cmd='tool', name='ladder')
        cam([800, -400, g + 90], [8, 90])
        pr = [e for c in ('prop_static', 'prop_dynamic') for e in ents(c) if model in (e.get('model') or '')]
        bx = pr[0]['box'] if pr else [[800, -8, g], [800, -8, g + 120]]
        mid = [(bx[0][k] + bx[1][k]) / 2 for k in range(3)]
        print('model box', bx)
        click3(mid)
        l4 = [x for x in ents('func_useableladder') if x['id'] not in (L1, L2, L3)]
        k4 = kv(l4[0]['id']) if l4 else {}
        print('fitted', model, k4)
        ok4 = bool(k4) and abs(vec(k4['point0'])[0] - mid[0]) < 24 and vec(k4['point0'])[1] < bx[0][1] - 8 and abs(vec(k4['point1'])[2] - bx[1][2]) < 2
        check(ok4, f'the path is fitted to the model: in front of it, up to its top {bx[1][2]}: {k4}')
        print(ed.shot('6_model'))
        ed.key('Escape')
        ed.call(cmd='tool', name='select')

    # 7. «Убрать лестницу» takes the step-offs too
    cam([300, -620, g + 160], [8, 90])
    ed.call(cmd='select', ids=[L2])
    ed.settle(10)
    n_d = len(ents('info_ladder_dismount'))
    cclick('ladder:remove', frames=10)
    check(all(x['id'] != L2 for x in ents('func_useableladder')) and len(ents('info_ladder_dismount')) == n_d - 1, '«Убрать лестницу» takes its step-off')
    ctrl('z')
    check(any(x['id'] == L2 for x in ents('func_useableladder')) and len(ents('info_ladder_dismount')) == n_d, 'Ctrl+Z brings both back')

    # 8. save: the file only gains; reopen keeps the keys
    ed.key('Escape')
    ctrl('s')
    check(wait(lambda: not ed.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
    after = open(path, encoding='utf-8').read()
    skip = ('versioninfo', 'viewsettings', 'cameras', 'cordons', 'cordon')
    bb = [b for n, b in blocks(before) if n not in skip]
    ab = [b for n, b in blocks(after) if n not in skip]
    lost = []
    for b in bb:
        name = b.split('{', 1)[0].strip()
        cands = [x for x in ab if x.split('{', 1)[0].strip() == name]
        if not any(all(op[0] in ('equal', 'insert') for op in difflib.SequenceMatcher(None, b.splitlines(), x.splitlines(), autojunk=False).get_opcodes()) for x in cands):
            lost.append(b[:100])
    check(not lost, f'everything of the map before is still there as written: {lost}')
    check(after.count('"func_useableladder"') == len(ents('func_useableladder')) and f'"point1" "64 -17 {g + 128}"' in after, 'saved: the ladders and their points')
    saved = {x['id']: kv(x['id']) for x in ents('func_useableladder')}
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    again = {x['id']: kv(x['id']) for x in ents('func_useableladder')}
    check(sorted((v['point0'], v['point1']) for v in saved.values()) == sorted((v['point0'], v['point1']) for v in again.values()), 'reopened: the same ladders')
    ed.call(cmd='select', ids=[min(again)])
    ed.settle(10)
    print(ed.shot('8_reopened'))

    # 9. a draft build has them in the BSP
    ed.key('Escape')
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
        text = B.lump(open(bsps[-1], 'rb').read(), 0).decode('latin1', errors='replace')
        es = bsp_ents(text)
        lads = [e for e in es if e.get('classname') == 'func_useableladder']
        one = [e for e in lads if e.get('point0') == f'64 -17 {g}' and e.get('point1') == f'64 -17 {g + 128}']
        check(len(lads) == len(again) and one, f'BSP: the ladders with their points: {lads}')
        dm = [e for e in es if e.get('classname') == 'info_ladder_dismount']
        check(len([d for d in dm if d.get('target') == name1]) == 2, f'BSP: the first ladder\'s two step-offs: {dm}')
    print(ed.shot('9_built'))
finally:
    ed.stop()
if not nmlib.FAILS:
    for d in ('maps', 'lad', 'autosave', 'out', 'edit', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
