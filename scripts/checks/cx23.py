"""Review #23: picking follows a brush edit at once, also while the background rebuild of the picking mesh
for an earlier edit is still running. Undo, redo and delete by keys; a ray straight down over the block is
cast the next frame after each."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])
LO, HI = [-8400, 11440, 649], [-8208, 11632, 777]
MID = [(LO[0] + HI[0]) / 2, (LO[1] + HI[1]) / 2]


def down(e):
    r = e.call(cmd='raycast', **{'from': [MID[0], MID[1], 3000], 'dir': [0, 0, -1]})
    return r.get('point', [0, 0, None])[2] if r.get('hit') else None


def wait_top(e, want, secs=60):
    t0 = time.time()
    while time.time() - t0 < secs:
        z = down(e)
        if z is not None and abs(z - want) < 0.5:
            return z
        time.sleep(0.5)
    return down(e)


e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'cx23')
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.call(cmd='camera', **CAM)
    floor = down(e)
    check(floor is not None and floor < LO[2] + 40, f'ground under the spot: {floor}')
    sid = e.call(cmd='brush', op='box', lo=LO, hi=HI)['created']
    z = wait_top(e, HI[2])
    check(z is not None and abs(z - HI[2]) < 0.5, f'the block is picked once things settle: {z}')
    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='select', brush=sid)
    v = e.ui()['view_rect']
    mid = [(v[0] + v[2]) / 2, v[1] + 20]

    # undo right away: the rebuild started now is still running when the ray is cast
    e.inp({'move': mid}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=2)
    z = down(e)
    check(z is not None and z < LO[2] + 40, f'undone block is not picked any more: {z}')
    # redo during that same rebuild
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=2)
    z = down(e)
    check(z is not None and abs(z - HI[2]) < 0.5, f'redone block is picked at once: {z}')
    # undo and redo in one go, then delete
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=2)
    z = down(e)
    check(z is not None and abs(z - HI[2]) < 0.5, f'after undo and redo in one go: {z}')
    # an undo starts a rebuild; a redo a few frames later lands while it runs. When that rebuild ends it must
    # not bring the undone state back while the next one is due
    wrong, n = 0, 0
    for gap in (1, 2, 3, 4, 6, 8):
        e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, {'wait': gap}, {'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=1)
        t0 = time.time()
        while time.time() - t0 < 1.5:
            x = down(e)
            n += 1
            wrong += x is None or abs(x - HI[2]) >= 0.5
    print('probes', n, 'wrong', wrong)
    check(not wrong, f'no probe while the rebuilds finish loses the block: {wrong} of {n}')
    e.call(cmd='brush', op='select', brush=sid)
    e.inp({'move': mid}, {'key': 'Delete'}, frames=2)
    gone = not e.try_call(cmd='brush', op='corners', brush=sid)[0]
    z = down(e)
    check(gone and z is not None and z < LO[2] + 40, f'deleted block is not picked: gone={gone} z={z}')
    time.sleep(8)
    e.settle(4)
    z = down(e)
    check(z is not None and z < LO[2] + 40, f'and stays so once the rebuilds are done: {z}')
    print(e.shot('end'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
