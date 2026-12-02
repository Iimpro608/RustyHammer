"""«Мои заготовки» by hand at scale 1.0: a button wired to a door is chosen by clicks, «Заготовка» in its card
names it and writes it with a picture to the user's folder; «Мои заготовки» in the catalogue lists it; held over
the floor, turned by R and put down by a click, the copy is the same door and button, turned a quarter and
standing where the pointer was, with names of its own and the button opening the copied door; the copy is
independent of the original; a second copy gets other names again; one Ctrl+Z takes a whole copy away; rename
and «Заменить выбранным» work from the catalogue; after a restart on another map the prefab is still listed
and is put down there wired as well. Usage: assets_prefab.py [scale]"""
import os, re, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'prefab_{str(scale).replace(".", "")}'
install_copy()
PREF = W + '/lad/RustyHammer/prefabs'
shutil.rmtree(PREF, ignore_errors=True)
DOORM = 'METAL/METALDOOR001'


def brush_ent(eid, cls, keys, solid, conn=''):
    k = ''.join(f'\t"{a}" "{b}"\n' for a, b in keys)
    c = f'\tconnections\n\t{{\n{conn}\t}}\n' if conn else ''
    return f'entity\n{{\n\t"id" "{eid}"\n\t"classname" "{cls}"\n{k}{c}{solid}}}\n'


EXTRA = (brush_ent(400, 'func_door', [('targetname', 'door_a'), ('speed', '100'), ('movedir', '0 0 0'), ('wait', '4'), ('spawnflags', '0')], box(200, 200, 0, 264, 216, 16, DOORM, 40))
         + brush_ent(401, 'func_button', [('targetname', 'btn_a'), ('speed', '5'), ('wait', '3'), ('spawnflags', '256')], box(300, 200, 0, 332, 232, 16, WALL, 41),
                     '\t\t"OnPressed" "door_a,Open,,0,-1"\n\t\t"OnPressed" "lamp_a,Toggle,,0,-1"\n'))


def ents_of(text):
    out = []
    for m in re.finditer(r'^entity\r?\n\{\r?\n(.*?)^\}\r?\n', text, re.S | re.M):
        body = m.group(0)
        keys = {}
        depth = 0
        for line in body.splitlines()[2:]:
            s = line.strip()
            if s == '{':
                depth += 1
            elif s == '}':
                depth -= 1
            elif depth == 0:
                kv = re.match(r'^"([^"]*)" "([^"]*)"$', s)
                if kv:
                    keys.setdefault(kv.group(1), kv.group(2))
        pts = [tuple(float(v) for v in p.split()) for p in re.findall(r'\(([-\d.e ]+)\)', ''.join(re.findall(r'"plane" "([^"]+)"', body)))]
        bb = None
        if pts:
            bb = ([min(p[k] for p in pts) for k in range(3)], [max(p[k] for p in pts) for k in range(3)])
        cm = re.search(r'connections\r?\n\t\{\r?\n(.*?)\t\}', body, re.S)
        conn = re.findall(r'"([^"]+)" "([^"]+)"', cm.group(1)) if cm else []
        out.append({'class': keys.get('classname', ''), 'keys': keys, 'box': bb, 'conn': conn, 'body': body})
    return out


def of(E, c):
    return [e for e in E if e['class'] == c]


def mid(bb):
    return [(bb[0][k] + bb[1][k]) / 2 for k in range(3)]


def size(bb):
    return [bb[1][k] - bb[0][k] for k in range(3)]


def wait(pred, what, timeout=30):
    t0 = time.time()
    while time.time() - t0 < timeout:
        if pred():
            return True
        time.sleep(0.2)
    check(False, f'timed out: {what}')
    return False


def floor_map(ed):
    """Window point of a floor point, from where the «Броня» ghost lands under two pointer positions."""
    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    ed.click('cat:game', frames=6)
    ed.click('thing:kind:armor', frames=4)
    v = ed.view()
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

    def ghost_at(x, y):
        ed.inp({'move': [x, y]}, frames=4)
        return (ed.call(cmd='ui').get('thing') or {}).get('ghost')
    # two pointer spots where the ghost lies on the floor itself, not on the light or a block
    good = []
    for dx, dy in ((-60, -60), (100, 50), (-120, 60), (140, -80), (40, 120), (-160, -120), (200, 100)):
        g = ghost_at(cx + dx, cy + dy)
        if g and abs(g[2]) < 1:
            good.append((cx + dx, cy + dy, g))
    good.sort(key=lambda s: s[0])
    check(len(good) >= 2, f'the ghost lies on the floor where it is measured: {len(good)}')
    (x0, y0, g0), (x1, y1, g1) = good[0], good[-1]
    kx, ky = (g1[0] - g0[0]) / (x1 - x0), (g1[1] - g0[1]) / (y1 - y0)
    ed.key('Escape', frames=3)
    ed.key('Escape', frames=3)
    return lambda x, y: [x0 + (x - g0[0]) / kx, y0 + (y - g0[1]) / ky]


def hold_and_put(ed, screen, slug, x, y, turns):
    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    ed.click('cat:prefabs', frames=6)
    ed.click(f'prefab:item:{slug}', frames=4)
    ed.inp({'move': screen(x, y)}, frames=6)
    for _ in range(turns):
        ed.key('r', frames=3)
    rep = ed.call(cmd='ui').get('prefab') or {}
    ed.inp({'click': 'left'}, frames=10)
    return rep


vmf = make_map('rhpref', EXTRA, roof=False)
ed = Ed(tag, args=[vmf], scale=scale)
slug = None
try:
    ed.wait_loaded()
    ed.call(cmd='camera', pos=[256, 256, 1100], ang=[89.9, 90])
    ed.settle(8)
    screen = floor_map(ed)
    # the door and the button chosen by clicks
    ed.inp({'move': screen(232, 208)}, {'wait': 2}, {'click': 'left'}, frames=6)
    ed.inp({'move': screen(316, 216)}, {'wait': 2}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=8)
    info = ed.call(cmd='brush', op='info')
    check(sorted(info.get('ids', [])) == [40, 41], f'the door and the button chosen by clicks: {info.get("ids")}')
    ed.call(cmd='ui', panel='props')
    ed.settle(6)
    ed.click('brush:prefab', frames=6)
    ed.wait_rect('prefab:name')
    ed.shot('1_ask')
    ed.click('prefab:name', frames=3)
    ed.inp({'text': 'Дверь с кнопкой'}, frames=3)
    ed.click('prefab:save', frames=10)
    lst = ed.call(cmd='prefab', op='list')
    check(len(lst) == 1 and lst[0]['name'] == 'Дверь с кнопкой', f'the prefab is listed: {lst}')
    if lst:
        slug = lst[0]['slug']
        check(lst[0]['things'] == 2 and lst[0]['blocks'] == 2, f'two things of two blocks: {lst[0]}')
        check(os.path.isfile(f'{PREF}/{slug}.vmf') and os.path.isfile(f'{PREF}/{slug}.png'), f'files in the user folder: {os.listdir(PREF) if os.path.isdir(PREF) else None}')
        png_size = os.path.getsize(f'{PREF}/{slug}.png') if os.path.isfile(f'{PREF}/{slug}.png') else 0
        check(png_size > 500, f'the picture is drawn: {png_size} bytes')
        ptext = open(f'{PREF}/{slug}.vmf', encoding='utf-8').read()
        P = ents_of(ptext)
        pb = [e['box'] for e in P if e['box']]
        lo = [min(b[0][k] for b in pb) for k in range(3)]
        hi = [max(b[1][k] for b in pb) for k in range(3)]
        check(abs((lo[0] + hi[0]) / 2) < 1 and abs((lo[1] + hi[1]) / 2) < 1 and abs(lo[2]) < 0.01, f'the prefab stands on its bottom middle at the origin: {lo} {hi}')

    # held, turned a quarter by R, put down by a click
    rep = hold_and_put(ed, screen, slug, 380, 400, 1)
    ed.settle(6)
    ed.shot('2_ghost_placed')
    at = rep.get('ghost')
    check(rep.get('held') == slug and at is not None, f'the prefab is in hand over the floor: {rep}')
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    E = ents_of(open(vmf, encoding='utf-8', newline='').read())
    doors, buttons = of(E, 'func_door'), of(E, 'func_button')
    check(len(doors) == 2 and len(buttons) == 2, f'a second door and button: {len(doors)} {len(buttons)}')
    if len(doors) == 2 and len(buttons) == 2 and at:
        od, cd = [d for d in doors if d['keys'].get('id') == '400'][0], [d for d in doors if d['keys'].get('id') != '400'][0]
        ob, cb = [b for b in buttons if b['keys'].get('id') == '401'][0], [b for b in buttons if b['keys'].get('id') != '401'][0]
        ax, ay = round(at[0]), round(at[1])
        # bottom middle of the pair: x 200..332, y 200..232
        for o, c, what in ((od, cd, 'door'), (ob, cb, 'button')):
            rx, ry = mid(o['box'])[0] - 266, mid(o['box'])[1] - 216
            want = [ax - ry, ay + rx]
            got = mid(c['box'])
            check(abs(got[0] - want[0]) < 0.6 and abs(got[1] - want[1]) < 0.6, f'the {what} stands turned a quarter about the pointer: {got[:2]} want {want}')
            s0, s1 = size(o['box']), size(c['box'])
            check(abs(s1[0] - s0[1]) < 0.01 and abs(s1[1] - s0[0]) < 0.01 and abs(s1[2] - s0[2]) < 0.01, f'the {what} is the same block turned: {s0} -> {s1}')
            check(abs(c['box'][0][2] - round(at[2])) < 0.6, f'the {what} stands on the floor: z {c["box"][0][2]}')
            skip = ('id', 'targetname', 'rh_name', 'origin', 'movedir')
            same = {k: v for k, v in o['keys'].items() if k not in skip}
            copy = {k: v for k, v in c['keys'].items() if k not in skip}
            check(same == copy, f'the {what} has the same settings: {same} vs {copy}')
            if 'movedir' in o['keys']:
                a0, a1 = [float(v) for v in o['keys']['movedir'].split()], [float(v) for v in c['keys']['movedir'].split()]
                check(abs((a1[1] - a0[1]) % 360 - 90) < 0.01, f'the {what} opens the way it turned: movedir {a0} -> {a1}')
            check(c['keys'].get('targetname') not in (None, '', o['keys'].get('targetname')), f'the {what} copy has a name of its own: {c["keys"].get("targetname")}')
        tg = [i.split(',')[0] for e, i in cb['conn'] if e == 'OnPressed']
        check(cd['keys']['targetname'] in tg and 'door_a' not in tg, f'the copied button opens the copied door: {tg} door {cd["keys"]["targetname"]}')
        check('lamp_a' in tg, 'a wire to something outside the prefab stays as it was')
        check([i.split(',')[0] for e, i in ob['conn']] == ['door_a', 'lamp_a'], 'the original button still opens the original door')
        cdid = int(cd['keys']['id'])
        ed.call(cmd='io', op='set', ent=cdid, kv={'speed': '300'})
        k0 = ed.call(cmd='io', op='get', ent=400)['kv']
        check(dict(k0).get('speed') == '100', f'the copy is independent: the original speed stays {dict(k0).get("speed")}')

    # a second copy: names of its own again; one undo takes it all
    n_before = len(ed.call(cmd='io', op='list') or [])
    hold_and_put(ed, screen, slug, 150, 380, 0)
    io2 = ed.call(cmd='io', op='list') or []
    names = [h['name'] for h in io2 if h['class'] in ('func_door', 'func_button')]
    check(len(io2) == n_before + 2 and len(set(n.lower() for n in names)) == len(names) == 6, f'a third pair with names of its own: {names}')
    ed.key('Escape', frames=3)
    ed.ctrl('z', frames=10)
    io3 = ed.call(cmd='io', op='list') or []
    check(len(io3) == n_before, f'one Ctrl+Z takes the whole copy away: {len(io3)} of {n_before}')
    ed.ctrl('y', frames=10)
    check(len(ed.call(cmd='io', op='list') or []) == n_before + 2, 'Ctrl+Y brings it back')
    ed.ctrl('z', frames=10)

    # rename from the catalogue
    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    ed.click('cat:prefabs', frames=6)
    ed.click(f'prefab:item:{slug}', frames=4)
    ed.click('prefab:rename', frames=4)
    ed.click('prefab:rename:text', frames=3)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, frames=2)
    ed.inp({'text': 'Склад: дверь'}, frames=3)
    ed.click('prefab:rename:ok', frames=6)
    lst = ed.call(cmd='prefab', op='list')
    check([p['name'] for p in lst] == ['Склад: дверь'], f'renamed from the catalogue: {lst}')
    ed.shot('3_catalogue')
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved again')
    ed.stop()

    # another map after a restart: the prefab is there and goes down wired
    vmf2 = make_map('rhpref2', roof=False)
    ed = Ed(tag + 'b', args=[vmf2], scale=scale)
    ed.wait_loaded()
    ed.call(cmd='camera', pos=[256, 256, 1100], ang=[89.9, 90])
    ed.settle(8)
    lst = ed.call(cmd='prefab', op='list')
    check([p['name'] for p in lst] == ['Склад: дверь'], f'after a restart the prefab is listed: {lst}')
    screen = floor_map(ed)
    hold_and_put(ed, screen, slug, 256, 300, 0)
    ed.settle(6)
    ed.shot('4_other_map')
    ed.key('Escape', frames=3)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved on the other map')
    E2 = ents_of(open(vmf2, encoding='utf-8', newline='').read())
    d2, b2 = of(E2, 'func_door'), of(E2, 'func_button')
    check(len(d2) == 1 and len(b2) == 1, f'door and button on the other map: {len(d2)} {len(b2)}')
    if d2 and b2:
        tg = [i.split(',')[0] for e, i in b2[0]['conn'] if e == 'OnPressed']
        check(d2[0]['keys'].get('targetname') in tg, f'wired there too: {tg} {d2[0]["keys"].get("targetname")}')
        check(DOORM.lower() in d2[0]['body'].lower(), 'the door keeps its material')

    # «Заменить выбранным»: the door alone replaces the pair
    # bottom middle of the pair at (256, 300): the door's middle is 34 west and 8 south of it
    ed.key('Escape', frames=3)
    ed.key('Escape', frames=3)
    check(not ed.call(cmd='brush', op='info').get('ids'), 'Esc lets go of the placed copy')
    ed.inp({'move': screen(222, 292)}, {'wait': 2}, {'click': 'left'}, frames=8)
    sel = ed.call(cmd='brush', op='info').get('ids', [])
    check(len(sel) == 1, f'the copied door chosen by a click: {sel}')
    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    ed.click('cat:prefabs', frames=6)
    ed.click(f'prefab:item:{slug}', frames=4)
    ed.click('prefab:replace', frames=8)
    lst = ed.call(cmd='prefab', op='list')
    check(lst and lst[0]['things'] == 1 and lst[0]['blocks'] == 1 and lst[0]['name'] == 'Склад: дверь', f'replaced by the chosen door, name kept: {lst}')
finally:
    ed.stop()
finish()
if not FAILS:
    for n in ('rhpref', 'rhpref2'):
        shutil.rmtree(f'{MAPS}/{n}', ignore_errors=True)
