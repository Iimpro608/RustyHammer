"""«Ломается» on a map from «Новая карта», through input: a block's card makes it a func_breakable that guesses
what it is made of from its texture; one undo takes it back; «стекло» offers a glass look and gives it to every
side; «с одного удара» sets its strength; «Когда разбили» → a lamp → «Включить» is a link on OnBreak; «Показать,
как разобьётся» plays the pieces; save → the file only gains; reopen keeps the keys and the link; a draft build
has the func_breakable with its brush model, keys and OnBreak in the BSP.
Usage: breakable.py [scale]
Own sandbox scratchpad/sbbreak, exe from WF_EXE (default housetarget release); deleted when everything passed."""
import difflib, glob, json, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
import newmap_bsp as B  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

SB = nmlib.SB
W = nmlib.W = SB + '/sbbreak'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfbreak.exe'
built = os.environ.get('WF_EXE', SB + '/housetarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'break{int(scale * 100)}'
for d in ('maps', 'lad', 'autosave', 'out', 'edit'):
    shutil.rmtree(f'{W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(built)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)

GLASS = 'glass/glasswindow007a'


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


def mats(ids):
    r = ed.call(cmd='mech', op='side_mats', ids=ids)
    return {m for i in ids for m in r[str(i)]}


def cls(brush):
    return owner(brush).get('class') if brush else None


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
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Окно'}, frames=4)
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

    g = round(max(ground_z(x, y) for x in (0, 128) for y in (0, 160)))
    A = new_box([0, 0, g - 16], [128, 8, g + 112])
    ed.call(cmd='place', **{'class': 'light'}, pos=[64, 160, g + 100], ground=False)
    lamp = ed.call(cmd='list', **{'class': 'light'}, limit=10)['entities'][0]['id']
    ed.key('Escape')
    cam([64, -420, g + 60], [6, 90])

    # 1. the block card makes it break; what it is made of comes from its texture
    click3((64, 0, g + 48))
    check(picked() == [A], 'a click picks the block')
    check(ed.rect('mech:make:break') is not None, 'the card offers «Ломается»')
    print(ed.shot('1_offer'))
    cclick('mech:make:break', frames=10)
    ids = picked()
    o = owner(ids[0]) if ids else {}
    check(o.get('class') == 'func_breakable', f'«Ломается» makes a func_breakable of the block: {o}')
    br = o.get('id')
    k = head(br) if br else {}
    check(k.get('material') == '8' and k.get('health') == '150', f'stone breaks as rocks, «крепкий»: {k}')
    check(ed.rect('mech:break:mat:0') and ed.rect('mech:break:strength:0') and ed.rect('mech:preview'), 'its card: what of, how strong, show')
    print(ed.shot('1_card'))
    ctrl('z')
    check(cls(A) != 'func_breakable', f'one undo makes it a plain block again: {owner(A)}')
    ctrl('y')
    ed.key('Escape')
    click3((64, 0, g + 48))
    ids = picked()
    o = owner(ids[0]) if ids else {}
    check(o.get('class') == 'func_breakable', f'redo makes it break again: {o}')
    br = o.get('id', br)

    # 2. glass: the look is offered and given to every side
    cclick('mech:break:mat:0', frames=8)
    check(head(br).get('material') == '0', f'«стекло»: material 0: {head(br).get("material")}')
    check(ed.rect('mech:break:glasslook') is not None, 'a glass look is offered for a stone-looking block')
    cclick('mech:break:glasslook', frames=10)
    check(mats(ids) == {GLASS}, f'every side is glass: {mats(ids)}')
    check(ed.rect('mech:break:glasslook') is None, 'and the offer goes away')
    print(ed.shot('2_glass'))

    # 3. strength in words
    cclick('mech:break:strength:0', frames=8)
    check(head(br).get('health') == '1', f'«с одного удара»: health 1: {head(br).get("health")}')

    # 4. «Когда разбили» → the lamp → «Включить»
    cclick('mech:add', frames=6)
    cam([64, -60, g + 160], [20, 90])
    click3((64, 160, g + 100))
    check(ed.rect('mech:act:TurnOn') is not None, 'the lamp is taken: «Включить» offered')
    cclick('mech:act:TurnOn', frames=10)
    l = ed.call(cmd='mech', op='links', ent=br)['links']
    check(l and l[0]['row']['event'] == 'OnBreak' and l[0]['row']['input'] == 'TurnOn', f'«Когда разбили» → свет → «Включить»: {l}')
    check(l and l[0].get('moment') == 'Когда разбили', f'the moment in plain words: {l and l[0].get("moment")}')

    # 5. the pieces it breaks into
    cam([64, -420, g + 60], [6, 90])
    cclick('mech:preview', frames=2)
    time.sleep(0.45)
    print(ed.shot('5_preview'))

    # 6. save: the file only gains; reopen keeps it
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
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    cam([64, -420, g + 60], [6, 90])
    click3((64, 0, g + 48))
    ids = picked()
    bid = owner(ids[0]).get('id') if ids else None
    k = head(bid) if bid else {}
    check(k.get('classname') == 'func_breakable' and k.get('material') == '0' and k.get('health') == '1', f'reopened: the same breakable: {k}')
    l = ed.call(cmd='mech', op='links', ent=bid)['links'] if bid else []
    check(l and l[0]['row']['event'] == 'OnBreak', 'reopened: its link')

    # 7. a draft build has it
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
        e = [x for x in bsp_ents(text) if x.get('classname') == 'func_breakable']
        check(e and e[0].get('model', '').startswith('*') and e[0].get('material') == '0' and e[0].get('health') == '1', f'BSP: the breakable with its brush model and keys: {e}')
        check(e and 'OnBreak' in e[0] and ',TurnOn,' in e[0]['OnBreak'], f'BSP: OnBreak → the lamp: {e and e[0].get("OnBreak")}')
finally:
    ed.stop()
if not nmlib.FAILS:
    for d in ('maps', 'lad', 'autosave', 'out', 'edit', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
