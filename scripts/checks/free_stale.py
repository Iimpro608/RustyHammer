"""«Применить правку блока» on a piece of a pipe, through real input: a stored edit of the map's edits file
moves one wedge of a pipe up; applied from «Проблемы», the pipe is left an ordinary build — its recipe is
gone from the file, not kept stale — in one undo step, and Ctrl+Z gives the pipe back with its recipe.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_stale.py
"""
import json
import os
import re
import shutil

from free_pipe_lib import *  # noqa: F401,F403

LIFT = 32.0


def solid_key(t):
    """Centre, size, materials and side count of a brush as the editor keys it (from its plane points)."""
    planes = re.findall(r'"plane" "([^"]+)"', t)
    mats = sorted({m.upper() for m in re.findall(r'"material" "([^"]+)"', t)})
    pts = [[float(x) for x in p.split()] for q in planes for p in re.findall(r'\(([^)]+)\)', q)]
    lo = [min(p[k] for p in pts) for k in range(3)]
    hi = [max(p[k] for p in pts) for k in range(3)]
    return dict(center=[round((lo[k] + hi[k]) / 2, 2) for k in range(3)], size=[round(hi[k] - lo[k], 2) for k in range(3)], mats=mats, sides=len(planes))


def show_problems(e):
    send(e, {'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'})
    send(e, {'text': 'Проблемы'})
    send(e, {'key': 'Enter'})


exe = F.setup()
edit = F.SB + '/edit/rp_widowsfield_a1.vmf'
e = F.Ed(exe, 'free_stale')
try:
    e.new_map('stale', size='small')
    e.call(cmd='camera', pos=[0, -700, 520], ang=[36, 90])
    e.call(cmd='brush', op='round', shape='pipe', lo=[-128, -128, 0], hi=[128, 128, 192])
    FRONT = (0, -123, 64)
    parts = whole(e, FRONT, 'made', 12)
    check(rnd(e).get('editable') is True, 'a pipe with its numbers')
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    # the map as the edits file's map, with one stored move of one wedge that the file no longer has
    shutil.copy(path, edit)
    first = text(e, parts[0])
    k = solid_key(first)
    rec = dict(id='s1', op='move_structure', label='труба', total=1,
               missing=[dict(hash='0', center=k['center'], size=k['size'], target=k['center'], mats=k['mats'], sides=k['sides'])],
               transform=dict(r=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], t=[0, 0, LIFT]))
    with open(F.SB + '/edit/.snapshot.json', 'w', encoding='utf-8') as f:
        json.dump({'_stale': [rec]}, f, ensure_ascii=False)
    e.call(cmd='open', path=edit)
    e.wait_loaded()
    e.call(cmd='camera', pos=[0, -700, 520], ang=[36, 90])
    ps = [p for p in e.call(cmd='brush', op='info').get('problems', []) if p['key'] == 's1']
    check(len(ps) == 1 and ps[0]['can_apply'], f'the stored edit is listed and can be applied: {ps}')
    parts = whole(e, FRONT, 'in the edits file\'s map', 12)
    check(rnd(e).get('editable') is True, 'still a pipe with its numbers before the edit')
    keys(e, 'Escape')
    show_problems(e)
    until(lambda: e.rect('stale:apply:s1') is not None)
    print(e.shot('problems'))
    u0 = undo_n(e)
    e.click('stale:apply:s1', frames=6)
    until(lambda: undo_n(e) == u0 + 1)
    check(undo_n(e) == u0 + 1, 'applied in one undo step')
    moved = [i for i in parts if text(e, i) and abs(G.bounds(text(e, i))[0][2] - LIFT) < 0.01]
    check(len(moved) == 1, f'one wedge went up {LIFT}: {moved}')
    e.call(cmd='save_as', path=F.MAPS + '/after.vmf')
    after = open(F.MAPS + '/after.vmf', encoding='utf-8').read()
    keys_now = re.findall(r'"rh_round" "([^"]*)"', after)
    check(keys_now == ['plain'], f'the pipe is an ordinary build in the file, no stale recipe: {keys_now}')
    # the pipe to the left of the open «Проблемы» window
    e.call(cmd='camera', pos=[420, -700, 520], ang=[36, 90])
    until(lambda: True, 0.3)
    got = whole(e, FRONT, 'after the edit', 12)
    check(rnd(e).get('editable') is False and e.rect('brush:outline_plain') is not None, f'the card says it is an ordinary build: {rnd(e)}')
    print(e.shot('applied'))
    keys(e, 'Escape')
    keys(e, 'z', ctrl=True)
    until(lambda: undo_n(e) == u0)
    got = whole(e, FRONT, 'undone', 12)
    check(rnd(e).get('editable') is True and all(abs(G.bounds(text(e, i))[0][2]) < 0.01 for i in got), f'Ctrl+Z: the pipe and its recipe back: {rnd(e)}')
finally:
    e.stop()
for f in (edit, F.SB + '/edit/.snapshot.json'):
    if os.path.exists(f):
        os.remove(f)
F.finish()
