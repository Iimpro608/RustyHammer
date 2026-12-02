"""«Невидимая стена» on a map from «Новая карта», through input: a block's card makes it an invisible wall for
players only (every side tools/toolsplayerclip), one undo puts its look back, «игроков и NPC» makes it
tools/toolsclip; it is drawn see-through and picked by a click; «Показывать в редакторе…» hides it (the layer
is off, a click no longer finds it) and shows it again; «Блок» with «Невидимая стена здесь» draws one;
«Сделать видимой» gives it the block material; save → the file only gains; reopen keeps the materials; a draft
build has a players-only clip brush and a players-and-NPC clip brush in the BSP.
Usage: clip.py [scale]
Own sandbox scratchpad/sbclip, exe from WF_EXE (default housetarget release); deleted when everything passed."""
import difflib, glob, json, os, re, shutil, struct, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
import newmap_bsp as B  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

SB = nmlib.SB
W = nmlib.W = SB + '/sbclip'
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfclip.exe'
built = os.environ.get('WF_EXE', SB + '/housetarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'clip{int(scale * 100)}'
for d in ('maps', 'lad', 'autosave', 'out', 'edit'):
    shutil.rmtree(f'{W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(built)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)

PLAYERS, ALL = 'tools/toolsplayerclip', 'tools/toolsclip'
# bspfile.h
CONTENTS_PLAYERCLIP, CONTENTS_MONSTERCLIP = 0x10000, 0x20000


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


def mats(i):
    return set(ed.call(cmd='mech', op='side_mats', ids=[i])[str(i)])


def picked():
    return ed.call(cmd='brush', op='info')['ids']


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


def helpers_visible():
    for l in ed.call(cmd='layers')['layers']:
        if l['code'] == 'helpers':
            return l['visible']
    return None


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


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Невидимые стены'}, frames=4)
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

    g = round(max(ground_z(x, y) for x in (0, 256, 512) for y in (-64, 0, 64)))
    A = new_box([0, 0, g - 16], [256, 16, g + 128])
    look = mats(A)
    cam([128, -520, g + 120], [8, 90])

    # 1. the block card makes it an invisible wall for players
    click3((128, 0, g + 64))
    check(picked() == [A], 'a click picks the block')
    check(ed.rect('mech:clip:players') and ed.rect('mech:clip:all'), 'the card offers «Сделать невидимой»: players / players and NPC')
    print(ed.shot('1_offer'))
    cclick('mech:clip:players', frames=10)
    check(mats(A) == {PLAYERS}, f'every side is the player clip: {mats(A)}')
    check(ed.rect('mech:clip:show') is not None, 'the card now says it is an invisible wall and offers «Сделать видимой»')
    print(ed.shot('1_players'))
    ctrl('z')
    check(mats(A) == look, f'one undo gives its look back: {mats(A)}')
    ctrl('y')
    check(mats(A) == {PLAYERS}, 'redo makes it invisible again')

    # 2. for NPCs too
    cclick('mech:clip:all', frames=10)
    check(mats(A) == {ALL}, f'«игроков и NPC» is the full clip: {mats(A)}')

    # 3. seen through and picked by a click; hidden with the switch
    ed.key('Escape')
    click3((128, 0, g + 64))
    check(picked() == [A], 'the see-through wall is picked by a click')
    print(ed.shot('3_seen'))
    cclick('mech:helpers', frames=10)
    check(helpers_visible() is False, 'the switch hides invisible walls and zones')
    ed.key('Escape')
    click3((128, 0, g + 64))
    check(A not in picked(), f'hidden, it is not picked: {picked()}')
    print(ed.shot('3_hidden'))
    ed.call(cmd='brush', op='select', brush=A)
    ed.settle(6)
    cclick('mech:helpers', frames=10)
    check(helpers_visible() is True, 'and shows them again')

    # 4. «Невидимая стена здесь» with «Блок»
    ed.key('Escape')
    if not ed.rect('tool:Блок'):
        ed.click('group:build', frames=6)
    if not ed.rect('tool:Блок') and ed.rect('group:more:build'):
        ed.click('group:more:build', frames=6)
    ed.click('tool:Блок', frames=6)
    ed.click('block:clip', frames=4)
    check(ed.rect('block:clip:players') and ed.rect('block:clip:all'), 'the «Блок» card: who it stops')
    print(ed.shot('4_block_card'))
    time.sleep(1.0)
    cam([384, -520, g + 300], [35, 90])
    a, b = px((320, -160, g)), px((448, -128, g))
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 3}, {'release': 'left'}, frames=12)
    nb = picked()
    C = nb[0] if nb else None
    check(C is not None and C != A and mats(C) == {PLAYERS}, f'a drag draws a players-only invisible wall: {nb} {C and mats(C)}')
    print(ed.shot('4_drawn'))
    ed.click('block:clip', frames=4)
    ed.call(cmd='tool', name='select')
    ed.key('Escape')

    # 5. «Сделать видимой»
    cam([584, -520, g + 300], [35, 90])
    D = new_box([520, -160, g - 16], [648, -128, g + 96])
    ed.call(cmd='mech', op='clip', ids=[D], all=False)
    ed.key('Escape')
    click3((584, -160, g + 48))
    check(picked() == [D], 'a click picks the third wall')
    cclick('mech:clip:show', frames=10)
    m = mats(D)
    check(m and not any(x.startswith('tools/') for x in m), f'«Сделать видимой» gives it a material: {m}')

    # 6. save: the file only gains; reopen keeps the materials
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
    check(after.upper().count('TOOLS/TOOLSCLIP') == 6 and after.upper().count('TOOLS/TOOLSPLAYERCLIP') == 6, 'saved: six sides of each clip')
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    check(mats(A) == {ALL} and C and mats(C) == {PLAYERS}, 'reopened: the same invisible walls')
    cam([256, -620, g + 200], [15, 90])
    print(ed.shot('6_reopened'))

    # 7. a draft build has them as clip brushes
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
        lump = B.lump(open(bsps[-1], 'rb').read(), 18)
        cont = [struct.unpack_from('<iii', lump, k)[2] for k in range(0, len(lump) - 11, 12)]
        players = [c for c in cont if c & CONTENTS_PLAYERCLIP and not c & CONTENTS_MONSTERCLIP]
        both = [c for c in cont if c & CONTENTS_PLAYERCLIP and c & CONTENTS_MONSTERCLIP]
        check(len(players) >= 1 and len(both) >= 1, f'BSP: a players-only clip brush and a players-and-NPC one: {len(players)} {len(both)} of {len(cont)}')
finally:
    ed.stop()
if not nmlib.FAILS:
    for d in ('maps', 'lad', 'autosave', 'out', 'edit', 'bin', 'base'):
        shutil.rmtree(f'{W}/{d}', ignore_errors=True)
finish()
