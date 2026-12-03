"""A road's own materials per part, by real input at scale 1.0 on a fresh flat map.
  1. «Дорога», «обочина», and in the panel «Свой материал…» for the surface and another for the shoulder, each
     picked in the material window; three clicks, Enter: one undo step, every surface piece's top in the
     surface material, every shoulder piece's in the shoulder one;
  2. a point dragged: one undo step, both kept, on every piece;
  3. a right click on the shoulder offers «Материал: обочина дороги…»; a pick there changes the shoulder only:
     every surface piece is byte for byte as it was; one undo step, and Ctrl+Z gives the shoulder back;
  4. saved, reopened: the record keeps both, a save of the reopened map is byte for byte the file; the card
     still works (a ready surface chosen: one step, the shoulder stays);
  5. a draft compile: no leak, the three materials are in the bsp.
usage: road_mats.py   env TER_EXE, TER_SB, TER_PORT"""
import os, re, shutil, struct, subprocess, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
os.environ.setdefault('TER_SB', SB + '/sbmat')
os.environ.setdefault('TER_PORT', '27945')
os.environ.setdefault('TER_EXE', SB + '/mattarget/release/rusty-hammer.exe')
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403

os.makedirs(SHOTS, exist_ok=True)
tag = 'road_mats'


def info(e):
    return e.call(cmd='shape', op='info')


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


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def pick_tile(e, word, skip=()):
    t0 = time.time()
    while time.time() - t0 < 15 and 'mat:search' not in rects(e):
        e.settle(3)
    e.click('mat:search', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': word}, frames=10)
    e.settle(12)
    names = [k for k in rects(e) if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map', 'mat:pack', 'mat:own_picture', 'mat:paste_picture') and not k.startswith('mat:pack:') and k[4:] not in skip]
    names.sort()
    if not names:
        return None
    e.click(names[0], frames=8)
    e.settle(8)
    return names[0][4:]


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


def solids(text):
    """id -> (text, top material) of every world solid."""
    out = {}
    for m in re.finditer(r'(?ms)^\tsolid\r?\n\t\{\r?\n\t\t"id" "(\d+)"(.*?)^\t\}', text):
        mats = re.findall(r'"material" "([^"]*)"', m.group(2))
        out[m.group(1)] = (m.group(0), mats[0].upper() if mats else '')
    return out


def road_rec(text):
    for b in re.split(r'(?m)^(?=entity\r?$)', text):
        if '"rh_shape" "road' in b:
            return b
    return ''


def ids_of(rec):
    return [x for x in ''.join(re.findall(r'"rh_ids(?:_\d+)?" "([^"]*)"', rec)).split(';') if x]


def parts(vmf):
    """(surface pieces, edge pieces) of the road in the saved map, as id -> (text, top material); told by the
    record's own split: the edge pieces lie beyond the surface's half width, the surface's inside it."""
    t = open(vmf, encoding='utf-8', newline='').read()
    rec = road_rec(t)
    sol = solids(t)
    ids = [i for i in ids_of(rec) if i in sol]
    return rec, {i: sol[i] for i in ids}


e = Ed(tag, args=('--start',))
try:
    maps = W + '/maps'
    shutil.rmtree(maps, ignore_errors=True)
    e.settle(5)
    e.call(cmd='new_map', name='дорога', size='small', ground='grass', time='day', dir=maps, force=True)
    e.opened()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    vmf = e.call(cmd='app', op='state').get('map')
    g = e.call(cmd='heightmap', op='sample', at=[[0, 0]])['z'][0] or 0
    e.call(cmd='camera', pos=[0, 0, g + 2600], ang=[89.9, 90])
    e.settle(12)

    # 1: the road tool, a shoulder, own materials for both parts from the panel
    e.call(cmd='select', clear=True)
    if not e.rect('tool:Дорога') and not e.rect('group:row:ground'):
        e.click('group:ground', frames=6)
    if not e.rect('tool:Дорога') and e.rect('group:more:ground'):
        e.click('group:more:ground', frames=6)
    e.click('tool:Дорога', frames=8)
    check(info(e)['armed'], '«Дорога» armed')
    e.click('shape:edge:2', frames=6)
    u = rects(e)
    check(all(k in u for k in ('shape:mat:0', 'shape:mat:own', 'shape:edge_mat:0', 'shape:edge_mat:own')), f'the panel has a row per part, each with «Свой материал…» ({sorted(k for k in u if k.startswith("shape:"))})')
    print(e.shot('rm_panel'))
    e.click('shape:mat:own', frames=8)
    MA = pick_tile(e, 'wood')
    e.click('shape:edge_mat:own', frames=8)
    MB = pick_tile(e, 'brick', skip=(MA,))
    i = info(e)
    print('   picked', MA, MB, i.get('mats'))
    MA, MB = (MA or '').upper(), (MB or '').upper()
    check(bool(MA) and bool(MB) and i.get('mats') == {'road': MA, 'edge': MB}, f'the panel holds both own materials ({i.get("mats")})')
    print(e.shot('rm_panel_own'))
    pts = [(-900, -200, g), (0, 150, g), (900, -200, g)]
    for p in pts:
        e.inp({'move': screen(e, p)}, {'sleep': 120}, {'press': 'left'}, {'sleep': 80}, {'release': 'left'}, {'sleep': 500}, frames=3)
    n0 = steps(e)
    e.key('Enter', frames=6)
    check(wait_steps(e, n0 + 1) == n0 + 1, 'Enter lays the road as one undo step')
    e.settle(10)
    rep = info(e)['report'] or {}
    check(set(rep.get('mats') or []) == {MA, MB}, f'the road is made of the two own materials ({rep.get("mats")})')
    save(e)
    rec, ps = parts(vmf)
    tops = [m for _, m in ps.values()]
    check(f'"rh_mats" "edge={MB};road={MA}"' in rec, f'the record keeps both ({re.findall(r"rh_mats[^\\n]*", rec)})')
    na, nb = tops.count(MA), tops.count(MB)
    check(na > 0 and nb > 0 and na + nb == len(tops), f'every piece\'s top is its part\'s: {na} surface, {nb} shoulder of {len(tops)}')
    print(e.shot('rm_made'))

    # 2: a point dragged
    i = info(e)
    check(i.get('sel') is not None, 'the road is selected')
    px = (i.get('pts_px') or [None, None])[1] or screen(e, pts[1])
    to = screen(e, (0, 420, g))
    n0 = steps(e)
    e.inp({'move': px}, {'sleep': 150}, {'press': 'left'}, {'drag': {'to': to, 'ms': 600}}, {'sleep': 150}, {'release': 'left'}, {'sleep': 300}, frames=6)
    check(wait_steps(e, n0 + 1) == n0 + 1, 'the point dragged: one undo step')
    save(e)
    rec, ps = parts(vmf)
    tops = [m for _, m in ps.values()]
    check(tops.count(MA) > 0 and tops.count(MB) > 0 and tops.count(MA) + tops.count(MB) == len(tops), f'moved: both materials kept on every piece ({tops.count(MA)}, {tops.count(MB)} of {len(tops)})')
    sel = info(e).get('sel') or {}
    check(sel.get('mats') == {'road': MA, 'edge': MB}, f'moved: the card still has both ({sel.get("mats")})')

    # 3: right click on the shoulder: only the shoulder changes
    surf0 = {k: v[0] for k, v in ps.items() if v[1] == MA}
    p1 = sel['pts'][1]
    # the shoulder beside the dragged point, the top of the bend: the width holds the shoulders, so the surface
    # reaches 48 from the line and the shoulder 48..96
    sh = (p1[0], p1[1] + 72, g)
    e.inp({'move': screen(e, sh)}, {'wait': 2}, {'press': 'right'}, {'wait': 2}, {'release': 'right'}, frames=6)
    e.settle(6)
    label = 'ctx:Материал: обочина дороги…'
    u = rects(e)
    check(label in u, f'the menu names the part: «Материал: обочина дороги…» ({sorted(k for k in u if k.startswith("ctx:Матер"))})')
    print(e.shot('rm_ctx'))
    n0 = steps(e)
    if label in u:
        e.click(label, frames=8)
        MC = (pick_tile(e, 'metal', skip=(MA.lower(), MB.lower())) or '').upper()
        check(wait_steps(e, n0 + 1) == n0 + 1, f'the pick is one undo step ({MC})')
        save(e)
        rec, ps = parts(vmf)
        tops = [m for _, m in ps.values()]
        surf1 = {k: v[0] for k, v in ps.items() if v[1] == MA}
        check(bool(MC) and tops.count(MC) > 0 and tops.count(MB) == 0, f'the shoulder took the new material ({tops.count(MC)} pieces), the old one is gone')
        check(surf1 == surf0, f'every surface piece is byte for byte as before ({len(surf1)} of {len(surf0)}, {sum(1 for k in surf0 if surf1.get(k) != surf0[k])} differ)')
        print(e.shot('rm_shoulder'))
        e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
        check(wait_steps(e, n0) == n0, 'Ctrl+Z: one step back')
        save(e)
        rec, ps = parts(vmf)
        tops = [m for _, m in ps.values()]
        check(tops.count(MB) > 0 and tops.count(MC) == 0 and tops.count(MA) == len(surf0), f'Ctrl+Z: the shoulder is back to {MB}, the surface as it was')
        e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=6)
        check(wait_steps(e, n0 + 1) == n0 + 1, 'Ctrl+Y: again')
        save(e)
    else:
        MC = MB
    final = open(vmf, 'rb').read()
finally:
    e.stop()

# 4: reopened
e = Ed(tag + '2', args=(vmf,))
try:
    e.opened()
    g = e.call(cmd='heightmap', op='sample', at=[[0, 0]])['z'][0] or 0
    e.call(cmd='camera', pos=[0, 0, g + 2600], ang=[89.9, 90])
    e.settle(12)
    e.call(cmd='save')
    e.settle(6)
    check(open(vmf, 'rb').read() == final, 'reopened and saved: the file is byte for byte the same')
    rec, ps = parts(vmf)
    # a click on the surface takes the road; its card still changes the surface alone
    # on the line near its first point, where the curve still heads for the second
    q0, q1 = pts[0], (0, 420)
    on = (q0[0] + (q1[0] - q0[0]) * 0.08, q0[1] + (q1[1] - q0[1]) * 0.08, g)
    e.inp({'move': screen(e, on)}, {'sleep': 120}, {'click': 'left'}, {'sleep': 300}, frames=6)
    e.settle(8)
    sel = info(e).get('sel') or {}
    check(sel.get('mats') == {'road': MA, 'edge': MC}, f'reopened: the road card has both own materials ({sel.get("mats")})')
    check('road:mat:own' in rects(e), 'reopened: the card shows the rows')
    print(e.shot('rm_reopened_card'))
    n0 = steps(e)
    e.click('road:mat:1', frames=8)
    check(wait_steps(e, n0 + 1) == n0 + 1, 'reopened: «Грунт» from the card is one undo step')
    rep = info(e)['report'] or {}
    check(set(rep.get('mats') or []) == {'NATURE/DIRTFLOOR003A', MC}, f'reopened: the surface is dirt, the shoulder stays ({rep.get("mats")})')
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=6)
    check(wait_steps(e, n0) == n0, 'reopened: Ctrl+Z')
    save(e)
finally:
    e.stop()

# 5: draft compile, the records left out as the editor's build does
sys.path.insert(0, r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools')
import hcommon as H
cdir = W + '/vbsp_road_mats'
shutil.rmtree(cdir, ignore_errors=True)
os.makedirs(cdir)
out = cdir + '/road_mats.vmf'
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
    check(MA in names and MC in names, f'draft compile: the own surface and shoulder are in the bsp ({MA in names}, {MC in names})')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
