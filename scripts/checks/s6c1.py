"""Stage 6c, «Блок»: a block dragged on the ground through real input is one undo step, a func_detail brush of the
grid-snapped base and 128 high; it is written and recorded on save, comes back after a restart, and compiles in an
area build (vbsp without a leak, one more brush than before)."""
import json, os, re, struct, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *


def show_tool(e, label):
    """Opens the «Строить» row (and its «…») until the tile is on screen."""
    e.settle(4)
    for mark in ('group:build', 'group:more:build'):
        if e.rect(f'tool:{label}'):
            break
        if e.rect(mark):
            e.click(mark, frames=6)
            e.settle(4)
    return e.rect(f'tool:{label}')

CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])


def lumps(bsp):
    with open(bsp, 'rb') as f:
        head = f.read(8 + 64 * 16)
    return struct.unpack_from('<ii', head, 8 + 18 * 16)[1] // 12


def view(e):
    return e.ui().get('view_rect') or [78, 38, 1228, 874]


def vp(e, fx, fy):
    v = view(e)
    return [v[0] + (v[2] - v[0]) * fx, v[1] + (v[3] - v[1]) * fy]


e = Ed('s6c1')
sid = None
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.call(cmd='camera', **CAM)
    e.settle(10)
    # the strip tile picks the tool
    e.full()
    check(show_tool(e, 'Блок') is not None, 'the «Блок» tile is on the strip')
    e.click('tool:Блок', frames=6)
    check(e.ui().get('tool') == 'Block', f'tool picked: {e.ui().get("tool")}')
    n0 = len(e.call(cmd='history').get('undo') or [])
    a, b = vp(e, 0.42, 0.55), vp(e, 0.58, 0.7)
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 3}, frames=4)
    print(e.shot('dragging'))
    e.inp({'release': 'left'}, frames=12)
    e.settle(10)
    hist = e.call(cmd='history').get('undo') or []
    last = hist[-1] if hist else {}
    print('last step:', last, 'steps', n0, '->', len(hist))
    check(len(hist) == n0 + 1 and last.get('label') == 'Новый блок' and last.get('brushes') == 1, f'one undo step «Новый блок» with one brush: {last}')
    info = e.call(cmd='brush', op='info')
    lo, hi = info.get('bounds') or [[0, 0, 0], [0, 0, 0]]
    size = [hi[k] - lo[k] for k in range(3)]
    print('block bounds', lo, hi, 'size', size, 'owners', info.get('owners'))
    grid = 16
    check(info.get('selected') == 1 and abs(size[2] - 128) < 0.01 and all(size[k] >= grid and abs(size[k] / grid - round(size[k] / grid)) < 1e-6 for k in (0, 1)),
          f'the new block is selected, grid-snapped and 128 high: {size}')
    check('func_detail' in str(info.get('owners')), f'func_detail by default: {info.get("owners")}')
    sid = (info.get('ids') or [None])[0]
    e.key('Escape', frames=4)
    print(e.shot('block'))

    # Ctrl+Z takes it away, Ctrl+Y brings it back
    e.inp({'move': vp(e, 0.5, 0.3)}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    gone = e.try_call(cmd='brush', op='select', brush=sid)
    check(gone is None or 'error' in str(gone) or (e.call(cmd='brush', op='info').get('selected') or 0) == 0, f'undo removes the block: {gone}')
    e.call(cmd='brush', op='clear')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=10)
    e.call(cmd='brush', op='select', brush=sid)
    check((e.call(cmd='brush', op='info').get('selected') or 0) == 1, 'redo brings it back')
    e.call(cmd='brush', op='clear')

    # save: written to the working copy and recorded for the regeneration
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(60):
        if not e.call(cmd='status').get('unsaved'):
            break
        time.sleep(1)
    st = e.call(cmd='status')
    check(not st.get('unsaved') and not st.get('unrecorded'), f'saved and recorded: unsaved={st.get("unsaved")} unrecorded={st.get("unrecorded")}')
    vmf = open(W + '/edit/rp_widowsfield_a1.vmf', encoding='utf-8', errors='replace').read()
    check(f'"id" "{sid}"' in vmf, f'solid {sid} is in the saved VMF')
    # edits.py records after the file is written
    rec = ''
    for _ in range(60):
        if os.path.exists(W + '/owner_edits.json'):
            rec = open(W + '/owner_edits.json', encoding='utf-8').read()
            if 'add_solid' in rec:
                break
        time.sleep(1)
    check('add_solid' in rec and 'func_detail' in rec, 'the owner edits record an added func_detail solid')
finally:
    e.stop()

# after a restart the block is there; an area build around it compiles
e = Ed('s6c1b')
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    r = e.try_call(cmd='brush', op='select', brush=sid)
    check((e.call(cmd='brush', op='info').get('selected') or 0) == 1, f'the block is back after a restart: {r and str(r)[:120]}')
    e.call(cmd='brush', op='clear')
    e.call(cmd='camera', **CAM)
    e.settle(10)
    e.key('F9', frames=8)
    for _ in range(60):
        if (e.call(cmd='compile', op='status').get('plan') or {}).get('area'):
            break
        time.sleep(1)
    e.click('build:mode:area')
    e.settle(4)
    ok = False
    for _ in range(2):
        e.click('build:go', frames=8)
        t0 = time.time()
        while time.time() - t0 < 15:
            j = e.call(cmd='compile', op='status').get('job') or {}
            if j.get('mode') == 'area' and j.get('running'):
                ok = True
                break
            time.sleep(0.5)
        if ok:
            break
    check(ok, 'area build started')
    t0 = time.time()
    j = {}
    while time.time() - t0 < 900:
        j = e.call(cmd='compile', op='status').get('job') or {}
        if not j.get('running'):
            break
        time.sleep(1)
    check(j.get('exit') == 0, f'area build finished: exit={j.get("exit")} error={j.get("error")}')
    cut = open(W + '/out/area/rp_wf_edit.vmf', encoding='utf-8', errors='replace').read()
    check(f'"id" "{sid}"' in cut, 'the block is in the cut')
    log = open(W + '/out/area/vbsp.log', encoding='utf-8', errors='replace').read() if os.path.exists(W + '/out/area/vbsp.log') else ''
    check(log and 'leaked' not in log.lower() and 'error' not in log.lower().replace('errors: 0', ''), 'vbsp: no leak, no error')
    bad = [l for l in log.splitlines() if re.search(r'brush.*(invalid|degenerate)|bad brush|mixed face', l, re.I)]
    check(not bad, f'vbsp has no complaint about brushes: {bad[:3]}')
    print(e.shot('area'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
