"""The look of a river: the ground paint of its bank and the map's one water material, by real input at scale 1.0
on a fresh map.
  1. «Река по точкам» armed: the panel has the water row (ready looks, «Свой…») and its plain line; a ready
     look picked while the map has no water is what the new river is made of;
  2. four clicks, Enter: the river, one undo step; its card has «Берег и дно» and the water row;
  3. a ground paint picked for the bank on the card: one undo step, the record keeps it, the bank's paint
     changes; a dragged point keeps it (one step); «сам подберу» takes it off, Ctrl+Z gives it back;
  4. another water look on the card: every water brush of the map in it, one step, Ctrl+Z gives the old one;
  5. saved, reopened: the record keeps the paint, a save of the reopened map is byte for byte the file;
  6. a draft compile: no leak, the water material and the bank's paint are in the bsp.
usage: water_mats.py   env TER_EXE, TER_SB, TER_PORT"""
import os, re, shutil, struct, subprocess, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
os.environ.setdefault('TER_SB', SB + '/sbmat2_water')
os.environ.setdefault('TER_PORT', '27948')
os.environ.setdefault('TER_EXE', SB + '/mattarget/release/rusty-hammer.exe')
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403

os.makedirs(SHOTS, exist_ok=True)
tag = 'water_mats'
LOOKS = ['nature/water_coast01', 'nature/water_canals_water_clear', 'nature/water_canals_water_murky', 'nature/sewer_waterdarkfog']


def info(e):
    return e.call(cmd='shape', op='info')


def steps(e):
    return e.call(cmd='status').get('undo', 0)


def wait_steps(e, n, t=40):
    t0 = time.time()
    while time.time() - t0 < t and steps(e) != n:
        e.settle(3)
    e.settle(4)
    return steps(e)


def rects(e):
    return e.ui().get('rects') or {}


def ctrl(e, k):
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=6)


def save(e):
    ctrl(e, 's')
    t0 = time.time()
    while time.time() - t0 < 180:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if e.rect('report:ok'):
                e.click('report:ok')
            return
        time.sleep(0.3)
    raise RuntimeError('save did not finish')


def rec_of(text):
    for b in re.split(r'(?m)^(?=entity\r?$)', text):
        if '"rh_shape" "water' in b:
            return b
    return ''


def water_mats(text):
    """The materials of the water brushes' tops: the sides of solids with a water material."""
    out = set()
    for m in re.finditer(r'(?ms)^\tsolid\r?\n\t\{(.*?)^\t\}', text):
        ms = [x.lower() for x in re.findall(r'"material" "([^"]*)"', m.group(1)) if not x.upper().startswith('TOOLS/')]
        if ms and all('water' in x for x in ms):
            out |= set(ms)
    return out


maps = W + '/maps'
shutil.rmtree(maps, ignore_errors=True)
e = Ed(tag, extra_env={'WF_MAPS_DIR': maps}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='берег', size='small', ground='grass', time='day', dir=maps, force=True)
    e.opened()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    g = e.call(cmd='heightmap', op='sample', at=[[0, 0]])['z'][0] or 0
    e.call(cmd='camera', pos=[0, 0, g + 4200], ang=[89.9, 90])
    e.settle(12)

    # 1: the panel
    e.call(cmd='select', clear=True)
    if not e.rect('tool:Река по точкам') and not e.rect('group:row:ground'):
        e.click('group:ground', frames=6)
    if not e.rect('tool:Река по точкам') and e.rect('group:more:ground'):
        e.click('group:more:ground', frames=6)
    e.click('tool:Река по точкам', frames=8)
    check(info(e)['armed'], '«Река по точкам» armed')
    u = rects(e)
    check(all(f'water:look:{k}' in u for k in (0, 1, 2, 3, 'own')), f'the panel has the water row ({sorted(k for k in u if k.startswith("water:"))})')
    print(e.shot('wm_panel'))
    e.click('water:look:1', frames=8)
    pts = [(-1500, -200, g), (-500, 300, g), (500, -200, g), (1500, 200, g)]
    for p in pts:
        q = e.call(cmd='house', op='screen', pts=[list(p)])['px'][0]
        e.inp({'move': q}, {'sleep': 120}, {'press': 'left'}, {'sleep': 80}, {'release': 'left'}, {'sleep': 550}, frames=3)
    n0 = steps(e)
    e.key('Enter', frames=6)
    check(wait_steps(e, n0 + 1) == n0 + 1, 'Enter makes the river as one undo step')
    e.settle(10)
    save(e)
    t = open(vmf, encoding='utf-8', newline='').read()
    check(water_mats(t) == {LOOKS[1]}, f'the river is of the look picked in the panel ({water_mats(t)})')
    check('rh_mats' not in rec_of(t), 'a river with no paint of its own has no rh_mats')
    print(e.shot('wm_river'))

    # 2, 3: the card, a bank paint
    u = rects(e)
    check('shape:paint' in u and 'water:look:own' in u, f'the card has «Берег и дно» and the water row ({sorted(k for k in u if k.startswith(("shape:", "water:")))})')
    vr = u.get('card:view')
    for k in ('shape:paint', 'water:look:own'):
        r = u.get(k)
        check(r and vr and r[2] <= vr[2] + 1, f'{k} fits in the card ({r}, {vr})')
    print(e.shot('wm_card'))
    X = pts[2]
    COL = [(X[0], y) for y in range(-900, 701, 20)]
    paint = lambda: e.call(cmd='heightmap', op='paint', at=[list(q) for q in COL])['paint']
    P0 = paint()
    e.click('shape:paint', frames=8)
    u = rects(e)
    opts = sorted((k for k in u if re.match(r'shape:paint:\d+$', k)), key=lambda k: int(k.rsplit(':', 1)[1]))
    check(len(opts) >= 2, f'the ground offers its paints ({opts})')
    print(e.shot('wm_paints'))
    chosen = None
    for k in reversed(opts):
        n0 = steps(e)
        if k not in rects(e):
            e.click('shape:paint', frames=8)
        e.click(k, frames=8)
        if wait_steps(e, n0 + 1) == n0 + 1:
            chosen = k
            break
    check(chosen is not None, f'a paint picked: one undo step ({chosen})')
    save(e)
    t = open(vmf, encoding='utf-8', newline='').read()
    bank = re.search(r'"rh_mats" "bank=([^"]*)"', rec_of(t))
    check(bank is not None, f'the record keeps the bank paint ({re.findall(r"rh_mats[^\\n]*", rec_of(t))})')
    P1 = paint()
    diff = sum(1 for a, b in zip(P0, P1) if a != b)
    check(diff > 0, f'the bank is painted otherwise ({diff} spots of {len(COL)})')
    print(e.shot('wm_bank'))
    # a point dragged
    i = info(e)
    sel = i.get('sel') or {}
    p1 = sel['pts'][1]
    a = e.call(cmd='house', op='screen', pts=[list(p1)])['px'][0]
    b = e.call(cmd='house', op='screen', pts=[[p1[0], p1[1] + 300, p1[2]]])['px'][0]
    n0 = steps(e)
    e.inp({'move': a}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': b, 'ms': 500}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
    check(wait_steps(e, n0 + 1) == n0 + 1, 'a dragged point: one undo step')
    save(e)
    t = open(vmf, encoding='utf-8', newline='').read()
    check(bank and f'"rh_mats" "bank={bank.group(1)}"' in rec_of(t), 'moved: the record keeps the bank paint')
    check(water_mats(t) == {LOOKS[1]}, f'moved: the water look stays ({water_mats(t)})')
    n0 = steps(e)
    e.click('shape:paint', frames=8)
    e.click('shape:paint:auto', frames=8)
    check(wait_steps(e, n0 + 1) == n0 + 1, '«сам подберу»: one step')
    save(e)
    check('rh_mats' not in rec_of(open(vmf, encoding='utf-8', newline='').read()), '«сам подберу»: the record drops the paint')
    ctrl(e, 'z')
    check(wait_steps(e, n0) == n0, 'Ctrl+Z')
    save(e)
    t = open(vmf, encoding='utf-8', newline='').read()
    check(bank and f'"rh_mats" "bank={bank.group(1)}"' in rec_of(t), 'Ctrl+Z: the paint is back')

    # 4: another water look on the card
    n0 = steps(e)
    e.click('water:look:2', frames=8)
    check(wait_steps(e, n0 + 1) == n0 + 1, 'another look: one undo step')
    save(e)
    t = open(vmf, encoding='utf-8', newline='').read()
    check(water_mats(t) == {LOOKS[2]}, f'every water brush in it ({water_mats(t)})')
    ctrl(e, 'z')
    check(wait_steps(e, n0) == n0, 'Ctrl+Z')
    ctrl(e, 'y')
    check(wait_steps(e, n0 + 1) == n0 + 1, 'Ctrl+Y')
    save(e)
    final = open(vmf, 'rb').read()
finally:
    e.stop()

# 5: reopened
e = Ed(tag + '2', args=(vmf,))
try:
    e.opened()
    e.settle(8)
    e.call(cmd='save')
    t0 = time.time()
    while time.time() - t0 < 60 and e.call(cmd='status').get('unsaved'):
        time.sleep(0.3)
    e.settle(6)
    check(open(vmf, 'rb').read() == final, 'reopened and saved: the file is byte for byte the same')
finally:
    e.stop()

# 6: draft compile, the records left out as the editor's build does
sys.path.insert(0, r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
import hcommon as H
cdir = W + '/vbsp_water_mats'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
out = cdir + '/water_mats.vmf'
src = open(vmf, encoding='utf-8', newline='').read()
blocks = re.split(r'(?m)^(?=entity\r?$)', src)
kept = [b for b in blocks if not (b.startswith('entity') and '"rh_shape"' in re.split(r'(?m)^}\r?$', b, maxsplit=1)[0])]
open(out, 'w', encoding='utf-8', newline='').write(''.join(kept))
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
    check(LOOKS[2].upper() in names, f'draft compile: the water look is in the bsp')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
