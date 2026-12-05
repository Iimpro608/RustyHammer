"""What the hand holds or has drawn on one map does nothing to the next one after Ctrl+Tab. A and B are the same
map with the same block in it (same ids, same place), so anything that leaked would land on B:
- a cut line drawn across the block on A, Ctrl+Tab, Enter on B: B is not cut;
- a road clicked out by points on A, Ctrl+Tab, Enter on B: no road on B;
- a plant stroke held on A through Ctrl+Tab, dragged on and let go on B: no plants on B.
After each, B has an empty undo list and its file as on disk; the tool in hand on B is «Выбор».
usage: tabs_gestures.py [scale] [simple]   (without simple: «Полный»)"""
import hashlib, os, shutil, sys, time
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
simple = 'simple' in sys.argv[2:]
tag = 'tabsgest_' + scale.replace('.', '') + ('_s' if simple else '_f')
A = f'{W}/maps/{tag}_a.vmf'
B = f'{W}/maps/{tag}_b.vmf'
install_copy()
shutil.rmtree(W + '/tabs', ignore_errors=True)
if os.path.exists(W + '/settings.json'):
    os.remove(W + '/settings.json')
shutil.copy2(TESTMAP, A)


def sha(p):
    return hashlib.sha256(open(p, 'rb').read()).hexdigest()


def same(a, b):
    return bool(a) and bool(b) and os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


def on_screen(path, timeout=180):
    t0 = time.time()
    while time.time() - t0 < timeout:
        ok, s = ed.try_call(cmd='status')
        if ok and s.get('loaded') and same(s.get('file'), path):
            ed.settle(6)
            return s
        time.sleep(0.2)
    raise RuntimeError(f'{path} did not come on screen')


def px(*pts):
    return ed.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click3(p, frames=8):
    q = px(p)[0]
    ed.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': 'left'}, frames=frames)
    ed.settle(6)


def ctrl_tab():
    ed.inp({'key_down': 'Control'}, {'key': 'Tab'}, {'key_up': 'Control'}, frames=4)


def ground_z(x, y):
    h = ed.call(cmd='raycast', **{'from': [x, y, 9000]}, dir=[0, 0, -1])
    check(h.get('hit') is True, f'the ground under ({x}, {y}) is found: {h}')
    return (h.get('point') or [x, y, 0])[2], h


def open_points(n, z, gap=60):
    """Ground points around the block whose spot in the window no panel or card covers (a larger scale crowds the
    view with the drawing panel, the column and the keys)."""
    rs = ed.ui().get('rects') or {}
    covers = [r for k, r in rs.items() if k != 'view' and not k.startswith('grip:')]
    view = rs.get('view') or [0, 0, 1e9, 1e9]
    cands = [(gx + dx, gy + dy, z) for dy in (-150, -250, -350, 150, 250) for dx in (-300, -150, 0, 150, 300)]
    out = []
    for p, q in zip(cands, px(*cands)):
        inside = view[0] + 8 < q[0] < view[2] - 8 and view[1] + 8 < q[1] < view[3] - 8
        free = not any(r[0] <= q[0] <= r[2] and r[1] <= q[1] <= r[3] for r in covers)
        if inside and free and all(abs(q[0] - o[1][0]) + abs(q[1] - o[1][1]) >= gap for o in out):
            out.append((p, q))
        if len(out) == n:
            break
    return [p for p, _ in out]


def b_untouched(what, b0):
    s = on_screen(B)
    tool = ed.ui().get('tool')
    check(not s['unsaved'] and s['undo'] == 0, f'{what}: B unchanged after the gesture (unsaved {s["unsaved"]}, {s["undo"]} steps)')
    check(tool == 'Select', f'{what}: «Выбор» in hand on B ({tool})')
    ed.call(cmd='save')
    check(sha(B) == b0, f'{what}: B saved is as it was on disk')


ed = None
try:
    ed = Ed(tag, {'WF_SCALE': scale, 'WF_MAPS_DIR': W + '/maps', 'WF_WINDOW': '1280x800'}, args=(A,))
    ed.wait_loaded()
    on_screen(A)
    if not simple:
        ed.call(cmd='settings', set={'simple': False})
    no = ed.rect('daylight:offer_no')
    if no:
        # the weather offer stands over the middle of the view
        ed.click('daylight:offer_no', frames=6)
    # open ground away from the house: the block, the road and the plants go there
    gx, gy = 1400.0, -1400.0
    gz, hit = ground_z(gx, gy)
    print('   ground', gz, hit.get('entity'))
    box = ed.call(cmd='brush', op='box', lo=[gx - 128, gy - 64, gz], hi=[gx + 128, gy + 64, gz + 128])['created']
    ed.key('Escape')
    ed.call(cmd='save')
    shutil.copy2(A, B)
    b0 = sha(B)
    ed.call(cmd='app', op='dialog_result', kind='open', path=B)
    on_screen(B)
    ed.call(cmd='tabs', op='switch', path=A)
    on_screen(A)
    box_b = ed.call(cmd='brush', op='text', brush=box)['text']

    # 1. a cut line across the block, then Enter on B
    ed.call(cmd='camera', pos=[gx, gy - 760, gz + 520], ang=[32, 90])
    ed.settle(10)
    ed.call(cmd='tool', name='select')
    ed.settle(4)
    click3((gx, gy, gz + 128))
    picked = ed.call(cmd='brush', op='info')['ids']
    check(picked == [box], f'cut: a click picks the block ({picked})')
    ed.click('brush:clip', frames=8)
    click3((gx + 8, gy - 48, gz + 128))
    click3((gx + 8, gy + 48, gz + 128))
    st = (ed.ui().get('cutline') or {}).get('stage')
    check(st == 2, f'cut: the line is drawn on A (stage {st})')
    ed.shot('cut_line_on_a')
    ctrl_tab()
    on_screen(B)
    st = (ed.ui().get('cutline') or {}).get('stage')
    check(st in (0, None), f'cut: on B no line is waiting (stage {st})')
    ed.key('Enter', frames=8)
    ed.settle(8)
    check(ed.call(cmd='brush', op='text', brush=box)['text'] == box_b, 'cut: the same block on B is whole')
    b_untouched('cut', b0)
    ctrl_tab()
    s = on_screen(A)
    check(not s['unsaved'], f'cut: A came back uncut (unsaved {s["unsaved"]})')

    # 2. a road clicked out by points, then Enter on B
    ed.call(cmd='camera', pos=[gx, gy, gz + 2600], ang=[89.9, 90])
    ed.settle(12)
    if not ed.rect('tool:Дорога') and not ed.rect('group:row:ground'):
        ed.click('group:ground', frames=6)
    if not ed.rect('tool:Дорога') and ed.rect('group:more:ground'):
        ed.click('group:more:ground', frames=6)
    check(bool(ed.rect('tool:Дорога')), 'road: «Дорога» is in the ground column')
    ed.click('tool:Дорога', frames=8)
    check(ed.call(cmd='shape', op='info').get('armed'), 'road: «Дорога» armed on A')
    pts = open_points(2, gz)
    check(len(pts) == 2, f'road: two open spots of ground in the view ({pts})')
    for p in pts:
        ed.inp({'move': px(p)[0]}, {'sleep': 120}, {'press': 'left'}, {'sleep': 80}, {'release': 'left'}, {'sleep': 500}, frames=3)
    n = len(ed.call(cmd='shape', op='info').get('pts') or [])
    check(n >= 2, f'road: two points clicked out on A ({n})')
    ed.shot('road_points_on_a')
    ctrl_tab()
    on_screen(B)
    check(not ed.call(cmd='shape', op='info').get('armed'), 'road: on B nothing is armed')
    ed.key('Enter', frames=8)
    ed.settle(8)
    b_untouched('road', b0)
    ctrl_tab()
    s = on_screen(A)
    check(not s['unsaved'], f'road: A came back without a road (unsaved {s["unsaved"]})')

    # 3. a plant stroke held through Ctrl+Tab
    ed.call(cmd='camera', pos=[gx, gy - 900, gz + 700], ang=[35, 90])
    ed.settle(10)
    if not ed.rect('tool:Растения'):
        ed.click('group:things', frames=6)
    check(bool(ed.rect('tool:Растения')), 'plants: «Растения» is in the things column')
    ed.click('tool:Растения', frames=6)
    if ed.rect('foliage:preset:forest'):
        ed.click('foliage:preset:forest', frames=4)
    ends = open_points(2, gz, gap=120)
    check(len(ends) == 2, f'plants: two open spots of ground for the stroke ({ends})')
    a, b = px(*ends)
    u0 = ed.call(cmd='status')['undo']
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2], 'frames': 20}}, {'wait': 3}, frames=6)
    held = ed.call(cmd='status')
    check(held['undo'] > u0, f'plants: the stroke plants on A while held ({u0} → {held["undo"]} steps)')
    ed.shot('plants_held_on_a')
    ctrl_tab()
    on_screen(B)
    ed.inp({'drag': {'to': b, 'frames': 20}}, {'wait': 3}, {'release': 'left'}, frames=12)
    ed.settle(8)
    ed.shot('plants_let_go_on_b')
    b_untouched('plants', b0)
except Exception as e:
    check(False, f'run broke: {e!r}')
finally:
    if ed:
        ed.stop()
print('FAILED:' if FAILS else 'ALL OK', len(FAILS))
sys.exit(1 if FAILS else 0)
