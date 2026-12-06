"""The ground as one thing, on a map made by «Новая карта», through input as a beginner works: a click takes the
whole ground (card, tint), a light or a block on it is still taken first, a frame never takes it, Shift+click lets a
piece go, the right-click menu offers it; «Материал всей земли» repaints every piece in one step (the brush's paint
kept, or with «и закрашенное тоже» wiped) and Ctrl+Z / Ctrl+Y give the same file back; Delete asks, deletes, and
Ctrl+Z gives the file back byte for byte; «Снег» (the map's own blend, as «Новая карта» writes it) on the ground
writes its material file once and survives a reopen, also on a map with no project beside it; «Положить землю» from
the command search lays it again in «Песок»; save → reopen; a draft build with the ground deleted (the sky box closes
the map) and with it laid again.

The control port makes the map, places the light and the block, saves and reads state; every ground action is a
click, a drag or a key.
usage: tgs.py [stage,...]  stages: sel, mat, snow, del, lay, open, build   env TER_SCALE for the UI scale"""
import json, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403
import terrain_h as T

ONLY = {x for x in (sys.argv[1].split(',') if len(sys.argv) > 1 else []) if x}
MAPS = W + '/maps'
scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'tgs{int(scale * 10)}'
GRASS, DIRT, ROCK = 'NATURE/BLENDDIRTGRASS001A', 'NATURE/BLENDDIRTDIRT001A', 'NATURE/BLENDROCKDIRT008C'
# the ground row of «Новая карта», in its order, and the own tile
TILES = ['grass', 'dirt', 'mud', 'sand', 'rock', 'snow', 'custom']
OWN_TEX = {'snow': 'nature/snowfloor001a', 'sand': 'nature/sandfloor009a'}


def own_vmt(folder, stem, key):
    """The map's own blend for ground `key` in the resources folder beside the map."""
    return f'{folder}/content/materials/rh_{stem}/ground_{key}.vmt'


def is_own(path, key):
    try:
        t = open(path, encoding='utf-8').read()
    except OSError:
        return False
    return t.startswith('"WorldVertexTransition"') and f'"$basetexture2" "{OWN_TEX[key]}"' in t


def stage(k):
    return not ONLY or k in ONLY


def rects(e):
    return (e.ui() or {}).get('rects', {})


def wait_rect(e, name, secs=10):
    t0 = time.time()
    while time.time() - t0 < secs:
        r = rects(e).get(name)
        if r:
            return r
        e.settle(4)
    return None


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def click(e, name, frames=6):
    r = wait_rect(e, name, 5)
    if not r:
        check(False, f'«{name}» on screen')
        return False
    e.inp({'move': mid(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
    return True


def view(e):
    u = e.ui()
    v, z = u['view_rect'], u.get('zoom') or 1
    return [v[0] * z, v[1] * z, v[2] * z, v[3] * z]


def vp(e, fx, fy):
    v = view(e)
    return [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]


def px(e, p):
    return e.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def click_at(e, p, shift=False, frames=8):
    if shift:
        e.inp({'move': p}, {'sleep': 150}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, {'sleep': 100}, frames=frames)
    else:
        e.inp({'move': p}, {'sleep': 150}, {'click': 'left'}, {'sleep': 100}, frames=frames)


def gs(e):
    return e.call(cmd='ground_sel', op='info')


def undo_n(e):
    return e.call(cmd='status').get('undo', 0)


def last_label(e):
    h = e.call(cmd='history').get('undo') or []
    return h[-1].get('label') if h else None


def ctrl(e, k):
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=6)


def save(e):
    ctrl(e, 's')
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if rects(e).get('report:ok'):
                click(e, 'report:ok')
            return open(MAP['path'], 'rb').read()
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def to_select(e):
    for _ in range(4):
        if e.ui().get('tool') == 'Select':
            return
        e.key('Escape', frames=4)


def ground(text):
    """{solid id: (material of the displaced side, its alphas)} of the world's ground squares."""
    out = {}
    for m in re.finditer(r'\n\tsolid\n\t\{\n\t\t"id" "(\d+)"(.*?)\n\t\}', text, re.S):
        body = m.group(2)
        if 'dispinfo' not in body:
            continue
        for s in re.finditer(r'\n\t\tside\n\t\t\{(.*?)\n\t\t\}', body, re.S):
            sb = s.group(1)
            if 'dispinfo' not in sb:
                continue
            mat = re.search(r'"material" "([^"]*)"', sb).group(1).upper()
            al = re.search(r'alphas\s*\{(.*?)\}', sb, re.S)
            alphas = [float(x) for row in re.findall(r'"row\d+" "([^"]*)"', al.group(1)) for x in row.split()] if al else []
            out[int(m.group(1))] = (mat, alphas)
    return out


def blocks(text):
    return re.findall(r'\n\tsolid\n\t\{.*?\n\t\}', text, re.S)


def text_of(b):
    return b.decode('utf-8').replace('\r\n', '\n')


def audit(e, where, box_names):
    """Cut or overlapping text inside the named boxes (the card, a question)."""
    u = e.ui() or {}
    r = u.get('rects') or {}
    boxes = [r[n] for n in box_names if n in r]
    t = u.get('texts') or {}

    def inside(rc):
        return any(rc[0] >= b[0] - 2 and rc[2] <= b[2] + 2 and rc[1] >= b[1] - 2 and rc[3] <= b[3] + 2 for b in boxes)
    cut = [c for c in t.get('cut') or [] if inside(c['rect'])]
    over = [o for o in t.get('overlap') or [] if inside(o['a_rect'])]
    check(boxes and not cut and not over, f'{where}: no cut or overlapping text ({len(cut)} cut {[c["text"] for c in cut][:4]}, {len(over)} over)')


def build(e, why):
    click(e, 'tool:Собрать', frames=10)
    click(e, 'build:mode:draft', frames=4)
    click(e, 'build:go', frames=10)
    job = {}
    t0 = time.time()
    while time.time() - t0 < 900:
        job = e.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running', True):
            break
        time.sleep(1)
    check(job.get('exit') == 0, f'{why}: the draft build exits 0 ({ {k: job.get(k) for k in ("mode", "exit", "why")} })')
    print(e.shot(f'build_{why[:12].replace(" ", "_")}'))
    if rects(e).get('job:close'):
        click(e, 'job:close', frames=8)
    to_select(e)
    return job


MAP = {}
os.makedirs(SHOTS, exist_ok=True)
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
if os.path.exists(f'{W}/settings.json'):
    os.remove(f'{W}/settings.json')
e = Ed(tag, extra_env={'WF_MAPS_DIR': MAPS}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='поле', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(6)
    MAP['path'] = e.call(cmd='app', op='state').get('map')
    print('map', MAP['path'])
    g0 = ground(text_of(open(MAP['path'], 'rb').read()))
    N = len(g0)
    print('ground squares', N)
    to_select(e)
    X, Y = -900.0, -900.0
    e.call(cmd='camera', pos=[X, Y - 1100, 900], ang=[38, 90])
    e.settle(10)

    # ------------------------------------------------------------------ sel: a click takes the ground, things still first
    if stage('sel'):
        light = e.call(cmd='place', **{'class': 'light'}, pos=[X + 260, Y, 40], ground=False)['id']
        e.call(cmd='brush', op='box', lo=[X - 360, Y - 64, 0], hi=[X - 232, Y + 64, 128])
        box = e.call(cmd='brush', op='info')['ids'][0]
        e.call(cmd='brush', op='clear')
        e.call(cmd='select', clear=True)
        e.settle(6)
        click_at(e, px(e, (X, Y + 200, 0)))
        s = gs(e)
        check(s['count'] == N and s['whole'] and s['sheet'], f'sel a click on the ground takes all of it: {s["count"]}/{N}, whole {s["whole"]}')
        check(wait_rect(e, 'ground:title', 3) is not None and all(rects(e).get(f'ground:look:{k}') for k in TILES), 'sel the card «Вся земля карты» with the tiles of «Новая карта»: ' + ', '.join(k for k in TILES if rects(e).get(f'ground:look:{k}')))
        check(s['tint'] and s['outline'] > 0, f'sel tint and outline drawn ({s["outline"]} outline points)')
        print(e.shot('selected'))
        audit(e, 'sel card', ['card:view'])
        # Shift+click lets one piece go
        click_at(e, px(e, (X, Y + 200, 0)), shift=True)
        s = gs(e)
        check(s['count'] == N - 1 and not s['whole'], f'sel Shift+click lets one piece go: {s["count"]}')
        check(wait_rect(e, 'ground:all', 3) is not None, 'sel the card offers «Вся земля карты» again')
        click(e, 'ground:all')
        check(gs(e)['count'] == N, 'sel «Вся земля карты» takes it all back')
        # a light and a block on the ground are taken first
        click_at(e, px(e, (X + 260, Y, 40)))
        sel = e.call(cmd='status').get('selection') or []
        check(gs(e)['count'] == 0 and sel == [light], f'sel a click on a light takes the light, not the ground ({sel})')
        click_at(e, px(e, (X - 296, Y, 128)))
        bi = e.call(cmd='brush', op='info')
        check(gs(e)['count'] == 0 and box in bi.get('ids', []), f'sel a click on a block takes the block, not the ground ({bi.get("ids")})')
        print(e.shot('block_taken'))
        e.key('Escape', frames=4)
        # a frame over the ground, the light and the block does not take the ground
        a, b = px(e, (X - 600, Y - 300, 0)), px(e, (X + 600, Y + 300, 0))
        e.inp({'move': a}, {'sleep': 120}, {'press': 'left'}, {'drag': {'to': b, 'frames': 12}}, {'sleep': 120}, {'release': 'left'}, {'sleep': 150}, frames=8)
        bi = e.call(cmd='brush', op='info')
        check(gs(e)['count'] == 0, f'sel a frame does not take the ground (blocks {bi.get("ids")})')
        print(e.shot('frame'))
        e.key('Escape', frames=4)
        e.key('Escape', frames=4)
        # the right-click menu
        p = px(e, (X, Y + 260, 0))
        e.inp({'move': p}, {'wait': 2}, {'press': 'right'}, {'wait': 2}, {'release': 'right'}, frames=6)
        e.settle(6)
        u = rects(e)
        check('ctx:Выбрать всю землю' in u and 'ctx:Материал всей земли…' in u and 'ctx:Удалить всю землю…' in u, f'sel the right-click menu on the ground offers it ({sorted(k for k in u if k.startswith("ctx:"))[:12]})')
        print(e.shot('ctx'))
        if 'ctx:Выбрать всю землю' in u:
            e.click('ctx:Выбрать всю землю', frames=8)
            check(gs(e)['count'] == N, 'sel the menu item takes all of it')
        else:
            e.key('Escape', frames=4)
        # Esc lets it go
        e.key('Escape', frames=4)
        check(gs(e)['count'] == 0, 'sel Esc lets the ground go')
        # take away the light and the block: the next stages read the ground alone
        e.call(cmd='select', ids=[light])
        e.call(cmd='delete')
        e.call(cmd='brush', op='select', brush=box)
        e.call(cmd='brush', op='delete')
        e.call(cmd='brush', op='clear')

    # ------------------------------------------------------------------ mat: one material on all of it
    if stage('mat'):
        # paint a stroke of the grass blend's other texture with «Красить»
        e.call(cmd='camera', pos=[X, Y, 1800], ang=[89.9, 90])
        e.settle(10)
        e.inp({'key': '3'}, frames=4)
        click(e, 'tool:Красить', frames=8)
        pal = e.call(cmd='disp', op='palette')
        pair = next(p for p in pal['pairs'] if p[0].upper() == GRASS)
        sw = (e.ui().get('terrain_tool') or {}).get('swatches') or []
        pick = next((i for i, (tex, _) in enumerate(sw) if tex == pair[1]), None)
        check(pick is not None, f'mat the grass blend\'s first texture is a swatch ({pair[1]})')
        click(e, f'paint:swatch:{pick or 0}', frames=6)
        a, b = vp(e, 0.4, 0.5), vp(e, 0.6, 0.5)
        steps = [{'move': a}, {'sleep': 120}, {'press': 'left'}] + [s for k in range(1, 21) for s in ({'move': [a[0] + (b[0] - a[0]) * k / 20, a[1]]}, {'sleep': 60})] + [{'release': 'left'}, {'sleep': 100}]
        e.inp(*steps, frames=6)
        to_select(e)
        before = save(e)
        g1 = ground(text_of(before))
        dabs = sum(1 for m, al in g1.values() if m == GRASS for x in al if abs(x - 255) > 8)
        check(dabs > 0, f'mat the brush painted {dabs} points')
        # the card: take the ground, «Земля»
        click_at(e, vp(e, 0.5, 0.25))
        s = gs(e)
        check(s['count'] == N and s['dabs'] > 0, f'mat the card sees the painted points ({s["dabs"]})')
        check(wait_rect(e, 'ground:painted_note', 3) is not None and wait_rect(e, 'ground:painted_too', 1) is not None, 'mat the card says what happens to the paint and offers «и закрашенное тоже»')
        print(e.shot('card_painted'))
        n0 = undo_n(e)
        click(e, 'ground:look:dirt', frames=8)
        check(undo_n(e) == n0 + 1, f'mat one click is one step ({last_label(e)})')
        after = save(e)
        g2 = ground(text_of(after))
        bad = []
        for sid, (m, al) in g1.items():
            m2, al2 = g2.get(sid, (None, []))
            if m == GRASS:
                if m2 != DIRT or len(al2) != len(al) or any(abs((255 - x) - y) > 0.51 for x, y in zip(al, al2)):
                    bad.append(sid)
            elif (m2, al2) != (m, al):
                bad.append(sid)
        check(len(g2) == N and not bad, f'mat «Земля»: every grass piece in the file is BLENDDIRTDIRT001A, the paint kept (mirrored blend); bad {bad[:6]}')
        print(e.shot('dirt'))
        ctrl(e, 'z')
        check(save(e) == before, 'mat Ctrl+Z: the file is as before, byte for byte')
        ctrl(e, 'y')
        check(save(e) == after, 'mat Ctrl+Y: the change again, byte for byte')
        # «и закрашенное тоже»: one even ground
        if gs(e)['count'] == 0:
            click_at(e, vp(e, 0.5, 0.25))
        click(e, 'ground:painted_too', frames=6)
        click(e, 'ground:look:rock', frames=8)
        g3 = ground(text_of(save(e)))
        odd = [sid for sid, (m, al) in g3.items() if m != ROCK or any(abs(x - 255) > 0.01 for x in al)]
        check(len(g3) == N and not odd, f'mat «Камень» with «и закрашенное тоже»: every piece rock, no paint left; odd {odd[:6]}')
        print(e.shot('rock'))
        ctrl(e, 'z')
        check(save(e) == after, 'mat Ctrl+Z after «Камень»')

    # ------------------------------------------------------------------ snow: the map's own blend, written once
    if stage('snow'):
        to_select(e)
        e.call(cmd='camera', pos=[X, Y - 1100, 900], ang=[38, 90])
        e.settle(8)
        folder = os.path.dirname(MAP['path']).replace('\\', '/')
        stem = os.path.splitext(os.path.basename(MAP['path']))[0]
        vmt = own_vmt(folder, stem, 'snow')
        if os.path.exists(vmt):
            os.remove(vmt)
        before = save(e)
        click_at(e, px(e, (X, Y + 200, 0)))
        check(gs(e)['count'] == N, 'snow the ground is taken')
        print(e.shot('card_tiles'))
        n0 = undo_n(e)
        click(e, 'ground:look:snow', frames=10)
        check(undo_n(e) == n0 + 1, f'snow one click is one step ({last_label(e)})')
        want = f'RH_{stem.upper()}/GROUND_SNOW'
        g5 = ground(text_of(save(e)))
        check(len(g5) == N and all(m == want for m, _ in g5.values()), f'snow every piece is the map\'s own snow blend {want}: {sorted({m for m, _ in g5.values()})}')
        check(is_own(vmt, 'snow'), f'snow its material file is written beside the map as «Новая карта» writes it ({vmt})')
        print(e.shot('snow'))
        made = os.path.getmtime(vmt)
        # another ground and snow again: the same file, not a second one
        click(e, 'ground:look:rock', frames=8)
        click(e, 'ground:look:snow', frames=8)
        mats = sorted(os.listdir(os.path.dirname(vmt)))
        check(os.path.getmtime(vmt) == made and mats == ['ground_snow.vmt'], f'snow chosen again: the file is kept, no second one ({mats})')
        snowy = save(e)
        e.call(cmd='open', path=MAP['path'], force=True)
        e.wait_loaded()
        e.settle(10)
        to_select(e)
        e.call(cmd='camera', pos=[X, Y - 1100, 900], ang=[38, 90])
        e.settle(8)
        click_at(e, px(e, (X, Y + 200, 0)))
        s = gs(e)
        check(s['count'] == N and s['base'].upper() == want and ground(text_of(save(e))) == ground(text_of(snowy)), f'snow reopened: the ground is the own snow blend ({s["base"]})')
        check(is_own(vmt, 'snow'), 'snow reopened: its material file is there')
        print(e.shot('snow_reopened'))
        # a map opened from a file with no project beside it: the file goes into a folder beside that map
        bare = MAPS + '/bare'
        shutil.rmtree(bare, ignore_errors=True)
        os.makedirs(bare)
        shutil.copy2(MAP['path'], bare + '/bare_field.vmf')
        e.call(cmd='open', path=bare + '/bare_field.vmf', force=True)
        e.wait_loaded()
        e.settle(10)
        to_select(e)
        e.call(cmd='camera', pos=[X, Y - 1100, 900], ang=[38, 90])
        e.settle(8)
        click_at(e, px(e, (X, Y + 200, 0)))
        click(e, 'ground:look:snow', frames=10)
        bvmt = own_vmt(bare, 'bare_field', 'snow')
        save(e)
        bg = ground(text_of(open(bare + '/bare_field.vmf', 'rb').read()))
        check(all(m == 'RH_BARE_FIELD/GROUND_SNOW' for m, _ in bg.values()) and is_own(bvmt, 'snow'), f'snow a map with no project: its own snow blend in {bvmt} ({sorted({m for m, _ in bg.values()})[:3]})')
        check(not any(f.endswith('.rhproj') for f in os.listdir(bare)), 'snow no project file is made beside that map')
        # a second map with no project in the same folder: its own blend, not the first map's
        shutil.copy2(MAP['path'], bare + '/bare_two.vmf')
        e.call(cmd='open', path=bare + '/bare_two.vmf', force=True)
        e.wait_loaded()
        e.settle(10)
        to_select(e)
        e.call(cmd='camera', pos=[X, Y - 1100, 900], ang=[38, 90])
        e.settle(8)
        click_at(e, px(e, (X, Y + 200, 0)))
        click(e, 'ground:look:snow', frames=10)
        save(e)
        b2 = ground(text_of(open(bare + '/bare_two.vmf', 'rb').read()))
        mats = sorted(os.listdir(bare + '/content/materials'))
        check(all(m == 'RH_BARE_TWO/GROUND_SNOW' for m, _ in b2.values()) and is_own(own_vmt(bare, 'bare_two', 'snow'), 'snow') and mats == ['rh_bare_field', 'rh_bare_two'],
              f'snow a second map with no project in that folder gets its own blend, not the first map\'s ({sorted({m for m, _ in b2.values()})[:3]}, {mats})')
        # «Сохранить как» into another folder: the blend goes beside the new file, nothing into the settings folder
        moved = MAPS + '/moved'
        shutil.rmtree(moved, ignore_errors=True)
        os.makedirs(moved)
        e.call(cmd='save_as', path=moved + '/moved_field.vmf')
        e.settle(6)
        to_select(e)
        click_at(e, px(e, (X, Y + 200, 0)))
        click(e, 'ground:look:sand', frames=10)
        save(e)
        mv = ground(text_of(open(moved + '/moved_field.vmf', 'rb').read()))
        check(all(m == 'RH_MOVED_FIELD/GROUND_SAND' for m, _ in mv.values()) and is_own(own_vmt(moved, 'moved_field', 'sand'), 'sand') and not os.path.exists(own_vmt(bare, 'moved_field', 'sand')),
              f'snow after «Сохранить как» into another folder the sand blend is written beside the new file ({sorted({m for m, _ in mv.values()})[:3]})')
        check(not os.path.exists(W + '/content') and not os.path.exists(W + '/lad/content'), 'snow nothing is written into the settings folder')
        print(e.shot('moved_sand'))
        e.call(cmd='open', path=MAP['path'], force=True)
        e.wait_loaded()
        e.settle(10)
        to_select(e)

    # ------------------------------------------------------------------ del: Delete asks, deletes, Ctrl+Z gives it back
    if stage('del'):
        to_select(e)
        e.call(cmd='camera', pos=[X, Y - 1100, 900], ang=[38, 90])
        e.settle(8)
        before = save(e)
        click_at(e, px(e, (X, Y + 200, 0)))
        check(gs(e)['count'] == N, 'del the ground is taken')
        e.key('Delete', frames=6)
        check(wait_rect(e, 'ground:ask:yes', 3) is not None and gs(e)['ask'], 'del Delete asks first')
        print(e.shot('ask_delete'))
        audit(e, 'del question', ['ground:ask:box'])
        # «Не удалять» changes nothing
        click(e, 'ground:ask:no', frames=6)
        check(not gs(e)['ask'] and len(ground(text_of(save(e)))) == N, 'del «Не удалять» keeps the ground')
        e.key('Delete', frames=6)
        n0 = undo_n(e)
        click(e, 'ground:ask:yes', frames=8)
        check(undo_n(e) == n0 + 1 and last_label(e) == 'Удалить землю', f'del one step «{last_label(e)}»')
        print(e.shot('deleted'))
        ctrl(e, 'z')
        back = save(e)
        if back != before:
            open(W + '/del_before.vmf', 'wb').write(before)
            open(W + '/del_back.vmf', 'wb').write(back)
        check(back == before, f'del Ctrl+Z gives the file back byte for byte ({len(before)} / {len(back)} bytes)')
        print(e.shot('undeleted'))
        # the card's button; saved and built without the ground, then Ctrl+Z
        click_at(e, px(e, (X, Y + 200, 0)))
        click(e, 'ground:delete', frames=6)
        click(e, 'ground:ask:yes', frames=8)
        gone = save(e)
        check(len(ground(text_of(gone))) == 0 and len(ground(text_of(before))) == N, 'del the card\'s «Удалить землю…»: no ground square left in the file')
        if stage('build') and scale == 1:
            build(e, 'ground deleted')
        ctrl(e, 'z')
        back = save(e)
        # a save in between writes the file anew: brushes an undo brings back after it go to the end of the world
        check(sorted(blocks(text_of(back))) == sorted(blocks(text_of(before))), 'del Ctrl+Z after a save and a build: every brush back with the same text')

    # ------------------------------------------------------------------ lay: «Положить землю» from the command search
    if stage('lay'):
        to_select(e)
        e.call(cmd='ground_sel', op='select', all=True)
        e.call(cmd='ground_sel', op='delete')
        save(e)
        ctrl(e, 'k')
        for c in 'Положить землю':
            e.inp({'text': c}, frames=2)
        print(e.shot('palette'))
        e.key('Enter', frames=10)
        check(wait_rect(e, 'ground:lay:yes', 4) is not None, 'lay the search opens «Положить землю»')
        check(all(rects(e).get(f'ground:lay:{k}') for k in TILES), 'lay the question offers the tiles of «Новая карта»: ' + ', '.join(k for k in TILES if rects(e).get(f'ground:lay:{k}')))
        click(e, 'ground:lay:sand', frames=4)
        print(e.shot('lay_ask'))
        audit(e, 'lay question', ['ground:lay:box'])
        n0 = undo_n(e)
        click(e, 'ground:lay:yes', frames=10)
        check(undo_n(e) == n0 + 1, f'lay one step «{last_label(e)}»')
        laid = save(e)
        g4 = ground(text_of(laid))
        t4 = T.Terrain(MAP['path'])
        top = [t4.height(x, y) for x in (-1500, 0, 1500) for y in (-1500, 0, 1500)]
        folder = os.path.dirname(MAP['path']).replace('\\', '/')
        stem = os.path.splitext(os.path.basename(MAP['path']))[0]
        sand = f'RH_{stem.upper()}/GROUND_SAND'
        check(len(g4) == N and all(m == sand and all(a == 255 for a in al) for m, al in g4.values()), f'lay {len(g4)}/{N} flat squares of «Песок», the map\'s own blend {sand}: {sorted({m for m, _ in g4.values()})[:3]}')
        check(is_own(own_vmt(folder, stem, 'sand'), 'sand'), 'lay the sand blend\'s file is written beside the map')
        check(all(h is not None and abs(h) < 0.01 for h in top), f'lay the ground is where it was, at 0: {top}')
        s = gs(e)
        check(s['count'] == N and s['whole'], 'lay the laid ground is selected')
        print(e.shot('laid'))

    # ------------------------------------------------------------------ open: save → reopen
    if stage('open'):
        kept = ground(text_of(save(e)))
        e.call(cmd='open', path=MAP['path'], force=True)
        e.wait_loaded()
        e.settle(10)
        to_select(e)
        e.call(cmd='camera', pos=[X, Y - 1100, 900], ang=[38, 90])
        e.settle(8)
        click_at(e, px(e, (X, Y + 200, 0)))
        s = gs(e)
        check(s['count'] == len(kept) and s['whole'], f'open reopened: a click takes all {s["count"]}/{len(kept)} squares, whole {s["whole"]}')
        check(ground(text_of(save(e))) == kept, 'open the ground is as saved')
        if stage('lay'):
            stem = os.path.splitext(os.path.basename(MAP['path']))[0]
            check(s['base'].upper() == f'RH_{stem.upper()}/GROUND_SAND' and is_own(own_vmt(os.path.dirname(MAP['path']), stem, 'sand'), 'sand'), f'open reopened: the laid sand is the own blend and its file is there ({s["base"]})')
        print(e.shot('reopened_card'))

    if stage('build') and scale == 1:
        e.call(cmd='ground_sel', op='clear')
        build(e, 'ground laid')
finally:
    e.stop()
print('FAILS', FAILS)
sys.exit(1 if FAILS else 0)
