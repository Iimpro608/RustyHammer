"""A house part's material from a right click on its side, by real input at scale 1.0 on a fresh flat map with
one room:
  1. a right click on the outside of the south wall offers «Материал: стена снаружи…»; a pick there is one undo
     step, goes into that wall's recipe (mo) and its outer side; its inside, its neighbours and the floor stay;
  2. the floor and the ceiling from inside the room the same way, each its own slot (mt, mb);
  3. Ctrl+Z gives the ceiling back, Ctrl+Y again;
  4. saved, reopened: a save of the reopened map is byte for byte the file; a right click on the inside of the
     north wall still repaints that side alone;
  5. a draft compile: no leak, the materials are in the bsp.
usage: house_mats.py   env TER_EXE, TER_SB, TER_PORT"""
import math, os, re, shutil, struct, subprocess, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
os.environ.setdefault('TER_SB', SB + '/sbmat')
os.environ.setdefault('TER_PORT', '27945')
os.environ.setdefault('TER_EXE', SB + '/mattarget/release/rusty-hammer.exe')
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403

os.makedirs(SHOTS, exist_ok=True)
tag = 'house_mats'


def steps(e):
    return e.call(cmd='status').get('undo', 0)


def wait_steps(e, n, t=30):
    t0 = time.time()
    while time.time() - t0 < t and steps(e) != n:
        e.settle(3)
    e.settle(4)
    return steps(e)


def rects(e):
    return e.ui().get('rects') or {}


def pick_tile(e, word, skip=()):
    t0 = time.time()
    while time.time() - t0 < 15 and 'mat:search' not in rects(e):
        e.settle(3)
    e.click('mat:search', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': word}, frames=10)
    e.settle(12)
    names = [k for k in rects(e) if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map', 'mat:pack', 'mat:own_picture', 'mat:paste_picture') and not k.startswith('mat:pack:') and k[4:].upper() not in skip]
    names.sort()
    if not names:
        return ''
    e.click(names[0], frames=8)
    e.settle(8)
    return names[0][4:].upper()


def screen(e, p):
    return e.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            return
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def house(vmf):
    """Each built part of the saved map: (kind, recipe tokens, side materials)."""
    t = open(vmf, encoding='utf-8', newline='').read()
    out = []
    for b in re.split(r'(?m)^(?=entity\r?$)', t):
        m = re.search(r'"rh_part" "([^"]*)"', b)
        if not m:
            continue
        kind, *rest = m.group(1).split(' ')
        tok = dict(x.split('=', 1) for x in rest if '=' in x)
        out.append((kind, tok, [x.upper() for x in re.findall(r'"material" "([^"]*)"', b)]))
    return out


def walls(vmf):
    """South, north, east, west wall by where their middle lies."""
    w = {}
    for kind, tok, mats in house(vmf):
        if not kind.startswith('wall'):
            continue
        a, b = [list(map(float, tok[k].split(','))) for k in ('a', 'b')]
        cx, cy = (a[0] + b[0]) / 2, (a[1] + b[1]) / 2
        side = ('n' if cy > 0 else 's') if abs(cy) > abs(cx) else ('e' if cx > 0 else 'w')
        w[side] = (tok, mats)
    return w


def slab(vmf, k):
    for kind, tok, mats in house(vmf):
        if kind.startswith('slab') and tok.get('k') == k:
            return tok, mats
    return {}, []


def ctx_pick(e, at, label, word, skip):
    """A right click at the world point `at`, the item `label`, a tile found by `word`: (material, menu shown)."""
    e.inp({'move': screen(e, at)}, {'wait': 2}, {'press': 'right'}, {'wait': 2}, {'release': 'right'}, frames=6)
    e.settle(6)
    u = rects(e)
    shown = label in u
    check(shown, f'the menu names the side: «{label[4:]}» ({sorted(k for k in u if k.startswith("ctx:Матер"))})')
    if not shown:
        print('   menu:', sorted(k for k in u if k.startswith('ctx')), e.call(cmd='camera'))
    print(e.shot(f'hm_ctx_{word}'))
    if not shown:
        e.key('Escape', frames=4)
        return '', False
    e.click(label, frames=8)
    return pick_tile(e, word, skip), True


R = 192
e = Ed(tag, args=('--start',))
try:
    maps = W + '/maps_house'
    shutil.rmtree(maps, ignore_errors=True)
    e.settle(5)
    e.call(cmd='new_map', name='дом', size='small', ground='grass', time='day', dir=maps, force=True)
    e.opened()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    g = e.call(cmd='heightmap', op='sample', at=[[0, 0]])['z'][0] or 0
    e.call(cmd='house', op='room', a=[-R, -R], b=[R, R])
    e.settle(8)
    save(e)
    w0 = walls(vmf)
    f0, c0 = slab(vmf, 'floor'), slab(vmf, 'ceiling')
    check(len(w0) == 4 and f0[0] and c0[0], f'a room: four walls, a floor, a ceiling ({sorted(w0)}, {bool(f0[0])}, {bool(c0[0])})')
    fz = float(f0[0]['z'].split(',')[1])
    cz = float(c0[0]['z'].split(',')[0])
    mid = (fz + cz) / 2
    e.call(cmd='select', clear=True)

    # 1: the south wall from outside
    e.call(cmd='camera', pos=[0, -R - 700, mid + 40], ang=[3, 90])
    e.settle(10)
    n0 = steps(e)
    MA, ok = ctx_pick(e, (0, -R, mid), 'ctx:Материал: стена снаружи…', 'brick', {w0['s'][0]['mo'].upper()})
    if ok:
        check(wait_steps(e, n0 + 1) == n0 + 1, f'the pick is one undo step ({MA})')
        save(e)
        w1 = walls(vmf)
        s0, s1 = w0['s'][0], w1['s'][0]
        check(bool(MA) and s1['mo'].upper() == MA, f'the south wall\'s recipe takes it as its outside ({s1["mo"]})')
        check(s1['mi'] == s0['mi'] and s1['me'] == s0['me'], f'its inside and edge stay ({s1["mi"]}, {s1["me"]})')
        check(MA in w1['s'][1] and w1['s'][1].count(s0['mi'].upper()) == w0['s'][1].count(s0['mi'].upper()), f'its sides: the outer in {MA}, as many inner ones as before')
        check(all(w1[k] == w0[k] for k in 'new'), 'the other three walls are as they were, recipe and sides')
        check(slab(vmf, 'floor') == f0 and slab(vmf, 'ceiling') == c0, 'the floor and the ceiling stay')
        print(e.shot('hm_wall_out'))

    # 2: inside the room, the floor and the ceiling; aside from the player start at the middle
    e.call(cmd='camera', pos=[110, -R + 40, mid], ang=[55, 90])
    e.settle(10)
    n0 = steps(e)
    MB, ok = ctx_pick(e, (110, -R + 40 + (mid - fz) / math.tan(math.radians(55)), fz), 'ctx:Материал: пол…', 'wood', {MA, f0[0]['mt'].upper()})
    if ok:
        check(wait_steps(e, n0 + 1) == n0 + 1, f'the floor: one undo step ({MB})')
    e.call(cmd='camera', pos=[110, -R + 40, mid], ang=[-55, 90])
    e.settle(10)
    n1 = steps(e)
    MC, ok = ctx_pick(e, (110, -R + 40 + (cz - mid) / math.tan(math.radians(55)), cz), 'ctx:Материал: потолок…', 'concrete', {MA, MB, c0[0]['mb'].upper()})
    if ok:
        check(wait_steps(e, n1 + 1) == n1 + 1, f'the ceiling: one undo step ({MC})')
    save(e)
    f1, c1 = slab(vmf, 'floor'), slab(vmf, 'ceiling')
    check(bool(MB) and f1[0].get('mt', '').upper() == MB and MB in f1[1], f'the floor\'s top is {MB}, recipe and side ({f1[0].get("mt")})')
    check(f1[0].get('mb') == f0[0].get('mb') and f1[0].get('mr') == f0[0].get('mr'), 'the floor\'s bottom and rim stay')
    check(bool(MC) and c1[0].get('mb', '').upper() == MC and MC in c1[1], f'the ceiling\'s underside is {MC} ({c1[0].get("mb")})')
    check(c1[0].get('mt') == c0[0].get('mt') and c1[0].get('mr') == c0[0].get('mr'), 'the ceiling\'s top and rim stay')
    print(e.shot('hm_inside'))

    # 3: undo the ceiling, redo it
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
    check(wait_steps(e, n1) == n1, 'Ctrl+Z: one step back')
    save(e)
    check(slab(vmf, 'ceiling')[0].get('mb') == c0[0].get('mb') and slab(vmf, 'floor')[0].get('mt', '').upper() == MB, 'Ctrl+Z: the ceiling is back, the floor keeps its pick')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=6)
    check(wait_steps(e, n1 + 1) == n1 + 1, 'Ctrl+Y: again')
    save(e)
    final = open(vmf, 'rb').read()
    w2 = walls(vmf)
finally:
    e.stop()

# 4: reopened
e = Ed(tag + '2', args=(vmf,))
try:
    e.opened()
    e.settle(8)
    e.call(cmd='save')
    e.settle(6)
    check(open(vmf, 'rb').read() == final, 'reopened and saved: the file is byte for byte the same')
    e.call(cmd='camera', pos=[110, -R + 40, mid], ang=[3, 90])
    e.settle(10)
    n0 = steps(e)
    MD, ok = ctx_pick(e, (110, R, mid), 'ctx:Материал: стена изнутри…', 'metal', {MA, MB, MC, w2['n'][0]['mi'].upper()})
    if ok:
        check(wait_steps(e, n0 + 1) == n0 + 1, f'reopened: the pick is one undo step ({MD})')
        save(e)
        w3 = walls(vmf)
        check(bool(MD) and w3['n'][0]['mi'].upper() == MD and w3['n'][0]['mo'] == w2['n'][0]['mo'], f'reopened: the north wall\'s inside is {MD}, its outside stays')
        check(all(w3[k] == w2[k] for k in 'sew'), 'reopened: the other walls are as they were')
    print(e.shot('hm_reopened'))
finally:
    e.stop()

# 5: draft compile
sys.path.insert(0, r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
import hcommon as H
cdir = W + '/vbsp_house_mats'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
out = cdir + '/house_mats.vmf'
shutil.copy(vmf, out)
r = subprocess.run([str(H.TOOLS / 'vbsp++.exe'), '-threads', '4', '-game', str(H.HAMMER_GAME), out], creationflags=0x4000, capture_output=True, text=True, errors='replace')
log = r.stdout + r.stderr
open(cdir + '/vbsp.txt', 'w', encoding='utf-8').write(log)
bad = [ln.strip() for ln in log.splitlines() if re.search(r'LEAK|leaked|Brush \d+: |invalid|Bad |mixed face|MAX_MAP|outside world|Error', ln)]
check(r.returncode == 0 and os.path.exists(out[:-4] + '.bsp'), f'draft compile: vbsp++ exit {r.returncode}, bsp made')
check(not bad, f'draft compile: no leak or bad brush ({bad[:5]})')
if os.path.exists(out[:-4] + '.bsp'):
    b = open(out[:-4] + '.bsp', 'rb').read()
    ofs, ln = struct.unpack('<ii', b[8 + 43 * 16:16 + 43 * 16])
    names = b[ofs:ofs + ln].decode('latin1').upper()
    got = [m for m in (MA, MB, MC, MD) if m]
    check(got and all(m in names for m in got), f'draft compile: the picked materials are in the bsp ({[(m, m in names) for m in got]})')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
