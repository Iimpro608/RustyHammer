"""Ctrl+Y of an addition picks what came back, as the addition did: a prop, a block and a sound zone, on a
sandbox copy of Widows Field, undo and redo by real keys. usage: redo_select.py [scale]"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from worldlib import *

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'rs{int(scale * 10)}'
fresh_sandbox()
install_copy()


def until(pred, timeout=10):
    t0 = time.time()
    while not pred() and time.time() - t0 < timeout:
        time.sleep(0.15)
    return pred()


def picked(ed):
    return set(ed.call(cmd='status').get('selection') or [])


def blocks(ed):
    return set(ed.call(cmd='brush', op='info').get('ids') or [])


def back_and_again(ed, what, ents, solids):
    """Clears the pick, Ctrl+Z, Ctrl+Y by keys; the redone thing must be picked again, nothing else."""
    ed.call(cmd='select', ids=[])
    ed.call(cmd='brush', op='clear')
    n = ed.call(cmd='status')['undo']
    ed.inp({'move': [600, 450]}, frames=2)
    ed.key('z', ctrl=True)
    check(until(lambda: ed.call(cmd='status')['undo'] == n - 1), f'{what}: Ctrl+Z takes it back')
    check(not (picked(ed) & ents) and not (blocks(ed) & solids), f'{what}: nothing of it is picked after Ctrl+Z')
    ed.key('y', ctrl=True)
    check(until(lambda: ed.call(cmd='status')['undo'] == n), f'{what}: Ctrl+Y brings it again')
    check(until(lambda: picked(ed) == ents and blocks(ed) == solids), f'{what}: Ctrl+Y picks it: things {sorted(picked(ed))} (want {sorted(ents)}), blocks {sorted(blocks(ed))} (want {sorted(solids)})')
    ed.shot(f'{what.replace(" ", "_")}_redone')


ed = Ed(tag, EDIT, scale)
try:
    ed.wait_loaded()
    ed.settle(20)
    cam = ed.call(cmd='camera')
    pos = cam.get('pos') or [-13350, -420, 260]
    for _ in range(120):
        try:
            ed.call(cmd='catalog', limit=1)
            break
        except RuntimeError:
            time.sleep(1)
    items = ed.call(cmd='catalog', limit=400)['items']
    model = next(i['model'] for i in items if i.get('static'))
    placed = ed.call(cmd='place', model=model, pos=[pos[0] + 200, pos[1], pos[2] - 100])
    pid = (placed.get('changed') or [placed.get('id')])[0]
    back_and_again(ed, 'prop', {pid}, set())

    lo = [round(pos[0]) + 300, round(pos[1]) + 300, round(pos[2]) - 120]
    sid = ed.call(cmd='brush', op='box', lo=lo, hi=[lo[0] + 64, lo[1] + 64, lo[2] + 64])['created']
    sid = sid[0] if isinstance(sid, list) else sid
    back_and_again(ed, 'block', set(), {sid})

    z = ed.call(cmd='world', op='zone_add', at=[pos[0] - 200, pos[1], pos[2] - 200])
    zid = ed.call(cmd='world', op='zones')['selected'] or z.get('id')
    back_and_again(ed, 'zone', {zid}, set())

    # a step that adds nothing leaves the pick alone
    ed.call(cmd='select', ids=[pid])
    ed.call(cmd='world', op='preset', preset='storm')
    ed.key('z', ctrl=True)
    ed.key('y', ctrl=True)
    time.sleep(0.5)
    check(picked(ed) == {pid}, f'redo of a weather change keeps the pick: {sorted(picked(ed))}')
finally:
    ed.stop()
done()
