"""The road's material rows fit, at 1280×800 and scale 1.0 (WF_WINDOW): the text audit (`ui` → `texts`) finds no
text cut at the side of its box and no lines over each other in the drawing panel (no edge, a kerb, a shoulder,
an own material picked) and in the card of a made road; and every row's chips lie inside the panel or the card.
usage: road_fit.py   env TER_EXE, TER_SB, TER_PORT"""
import os, shutil, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
os.environ.setdefault('TER_SB', SB + '/sbmat')
os.environ.setdefault('TER_PORT', '27945')
os.environ.setdefault('TER_EXE', SB + '/mattarget/release/rusty-hammer.exe')
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *  # noqa: F401,F403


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



SIZE = '1280x800'
bad = []


def look(e, where):
    e.settle(4)
    time.sleep(0.15)
    t = e.ui().get('texts') or {}
    cut, over = t.get('cut') or [], t.get('overlap') or []
    for c in cut:
        bad.append((where, 'cut', c['text'], c['rect'], c['box']))
    for o in over:
        bad.append((where, 'overlap', f"{o['a']} / {o['b']}", o['a_rect'], o['b_rect']))
    print(e.shot(f'fit_{where}'))
    return t.get('texts', 0)


def inside(e, prefix, where):
    """Every chip of the rows within the window's width."""
    u = rects(e)
    z = e.ui().get('zoom') or 1
    w = 1280 / z
    out = [k for k, r in u.items() if k.startswith(prefix) and r[2] > w + 0.5]
    check(not out, f'{where}: every chip of the rows inside the window ({out})')


e = Ed('road_fit', extra_env={'WF_WINDOW': SIZE, 'WF_SCALE': '1.0'}, args=('--start',))
try:
    maps = W + '/maps_fit'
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
    g = e.call(cmd='heightmap', op='sample', at=[[0, 0]])['z'][0] or 0
    e.call(cmd='camera', pos=[0, 0, g + 2600], ang=[89.9, 90])
    e.settle(12)
    if not e.rect('tool:Дорога') and not e.rect('group:row:ground'):
        e.click('group:ground', frames=6)
    if not e.rect('tool:Дорога') and e.rect('group:more:ground'):
        e.click('group:more:ground', frames=6)
    e.click('tool:Дорога', frames=8)
    check(info(e)['armed'], '«Дорога» armed')
    n = look(e, 'road_panel_plain')
    check(n > 10, f'the audit reads the panel ({n} texts)')
    for k, name in ((1, 'kerb'), (2, 'shoulder')):
        e.click(f'shape:edge:{k}', frames=6)
        look(e, f'road_panel_{name}')
        inside(e, 'shape:', f'drawing panel, {name}')
    e.click('shape:mat:own', frames=8)
    pick_tile(e, 'wood')
    e.click('shape:edge_mat:own', frames=8)
    pick_tile(e, 'brick')
    look(e, 'road_panel_own')
    inside(e, 'shape:', 'drawing panel, own materials')
    pts = [(-700, -150, g), (0, 150, g), (700, -150, g)]
    for p in pts:
        e.inp({'move': screen(e, p)}, {'sleep': 120}, {'press': 'left'}, {'sleep': 80}, {'release': 'left'}, {'sleep': 500}, frames=3)
    n0 = steps(e)
    e.key('Enter', frames=6)
    check(wait_steps(e, n0 + 1) == n0 + 1, 'the road laid')
    e.settle(8)
    check('road:mat:own' in rects(e), 'the road card is shown')
    look(e, 'road_card_own')
    inside(e, 'road:', 'road card, own materials')
    e.click('road:edge:1', frames=8)
    wait_steps(e, n0 + 2)
    look(e, 'road_card_kerb')
    inside(e, 'road:', 'road card, kerb')
finally:
    e.stop()
for b in bad:
    print('  ', b)
check(not [b for b in bad if b[1] == 'overlap'], f'{SIZE}: no lines over each other ({len([b for b in bad if b[1] == "overlap"])})')
check(not [b for b in bad if b[1] == 'cut'], f'{SIZE}: no text cut at the side of its box ({len([b for b in bad if b[1] == "cut"])})')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
