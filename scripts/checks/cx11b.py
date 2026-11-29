"""Review #11, the outside writer: Ctrl+S does not write over the working copy when another program changed it
after it was opened; the outside change stays on disk and the editor says why. Its own saves in a row go
through, and after opening the file again saving works."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

VMF = W + '/edit/rp_widowsfield_a1.vmf'
CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])


def ctrl_s(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(40):
        if not e.call(cmd='status').get('unsaved'):
            return True
        time.sleep(0.5)
    return False


def change(e, k):
    lo = [-8400 + 300 * k, 11440, 649]
    return e.call(cmd='brush', op='box', lo=lo, hi=[lo[0] + 64, lo[1] + 64, lo[2] + 64])['created']


def say(e):
    return str(e.ui().get('toast') or '') + ' ' + str(e.ui().get('status_msg') or '')


e = Ed('cx11b')
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.call(cmd='camera', **CAM)
    v = e.ui()['view_rect']
    e.inp({'move': [(v[0] + v[2]) / 2, v[1] + 30]}, frames=2)
    a = change(e, 0)
    check(ctrl_s(e), 'first save goes through')
    b = change(e, 1)
    check(ctrl_s(e), 'a second save in a row goes through')

    # another program writes the file
    time.sleep(1.2)
    text = open(VMF, encoding='utf-8', newline='').read()
    marker = '"comments" "outside edit"'
    assert text.count('"classname" "worldspawn"') == 1
    open(VMF, 'w', encoding='utf-8', newline='').write(text.replace('"classname" "worldspawn"', '"classname" "worldspawn"\n\t' + marker, 1))
    c = change(e, 2)
    saved = ctrl_s(e)
    m = say(e)
    print('refused:', m)
    check(not saved and e.call(cmd='status').get('unsaved'), 'the save after the outside change is refused, the edit stays unsaved')
    check('изменили снаружи' in m, f'and says why: {m}')
    disk = open(VMF, encoding='utf-8', newline='').read()
    check(marker in disk and f'"id" "{c}"' not in disk, 'the outside change is still on disk, nothing written over it')

    # open again (throwing the unsaved block away), then saving works and keeps the outside change
    e.call(cmd='open', force=True)
    e.wait_loaded()
    e.settle(10)
    d = change(e, 3)
    check(ctrl_s(e), 'after opening again the save goes through')
    disk = open(VMF, encoding='utf-8', newline='').read()
    check(marker in disk and f'"id" "{d}"' in disk, 'with the outside change and the new edit both in the file')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
