"""«Отрезать по линии», through real input.

- A block picked by a click; «Отрезать по линии» on its card; two clicks on its top put a line across it; the
  preview shows two halves; Enter keeps both: two proper blocks, volumes adding up to the block, the old faces'
  materials and texture axes kept. One Ctrl+Z gives the block back whole.
- Two blocks picked (Shift+click); a line drawn on the front face of one; a drag up tilts the cut by a step; a click on the
  half to throw away leaves one tilted part of each block, every one closed and convex, cut on the same plane.
- Saved and opened again the parts are there; a draft build goes through the compilers with no leak and no
  broken block. Frames are kept for looking at.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_cut.py
"""
import math

import fixlib as F
import freegeo as G
from fixlib import check


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click3(e, p, frames=8):
    q = px(e, p)[0]
    e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': 'left'}, frames=frames)
    e.settle(6)


def ctrl(e, k):
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)
    e.settle(6)


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def picked(e):
    return e.call(cmd='brush', op='info')['ids']


def cut_ui(e):
    return e.call(cmd='ui').get('cutline') or {}


def proper(name, texts):
    for t in texts:
        f = G.fault(t)
        check(f is None, f'{name}: every part is a closed convex block: {f}')


exe = F.setup()
e = F.Ed(exe, 'free_cut')
try:
    e.new_map('cut', size='small')
    A = e.call(cmd='brush', op='box', lo=[-128, -64, 0], hi=[128, 64, 128])['created']
    B = e.call(cmd='brush', op='box', lo=[192, -64, 0], hi=[448, 64, 128])['created']
    e.key('Escape')
    whole_a, whole_b = G.volume(text(e, A)), G.volume(text(e, B))
    sides_a = {tuple(round(x, 3) for x in s['n']): s for s in G.sides(text(e, A))}
    e.call(cmd='camera', pos=[160, -760, 520], ang=[32, 90])
    e.settle(8)

    # 1. one block, a straight cut, both parts kept
    e.call(cmd='tool', name='select')
    e.settle(4)
    click3(e, (0, 0, 128))
    check(picked(e) == [A], f'a click picks the block: {picked(e)}')
    e.click('brush:clip', frames=8)
    u0 = e.status()['undo']
    text_b = text(e, B)
    # a line drawn and then Esc: nothing is cut, the tool waits for a new line
    click3(e, (-40, -48, 128))
    click3(e, (-40, 48, 128))
    check(cut_ui(e).get('stage') == 2, f'a line drawn for Esc: {cut_ui(e)}')
    e.key('Escape', frames=6)
    e.settle(4)
    check(cut_ui(e).get('stage') == 0 and e.status()['undo'] == u0 and abs(G.volume(text(e, A)) - whole_a) < 0.01,
          f'Esc drops the line, nothing cut: {cut_ui(e).get("stage")} undo {e.status()["undo"]}')
    check(e.call(cmd='ui').get('tool_row') == 'tool.clip', f'the tool stays in hand after Esc: {e.call(cmd="ui").get("tool_row")}')
    click3(e, (8, -48, 128))
    check(cut_ui(e).get('stage') == 1, f'the first click starts the line: {cut_ui(e)}')
    q = px(e, (8, 48, 128))[0]
    e.inp({'move': q}, {'wait': 6}, frames=4)
    print(e.shot('1_line'))
    e.inp({'click': 'left'}, frames=8)
    e.settle(8)
    c = cut_ui(e)
    check(c.get('stage') == 2 and c.get('pieces') == 1, f'the second click ends it, a preview of one block: {c}')
    print(e.shot('1_preview'))
    e.key('Enter', frames=10)
    e.settle(8)
    parts = picked(e)
    texts = [text(e, i) for i in parts]
    check(len(parts) == 2 and all(texts), f'Enter cuts the block in two: {parts}')
    proper('straight', texts)
    vols = [G.volume(t) for t in texts]
    check(abs(sum(vols) - whole_a) < 0.5, f'the two volumes add up to the block: {vols} vs {whole_a}')
    xs = sorted(round(G.bounds(t)[0][0]) for t in texts) + sorted(round(G.bounds(t)[1][0]) for t in texts)
    check(sorted(xs) == [-128, 0, 0, 128] or sorted(xs) == [-128, 8, 8, 128], f'cut on the grid line x 0 (or 8): {xs}')
    for t in texts:
        for s in G.sides(t):
            k = tuple(round(x, 3) for x in s['n'])
            if k in sides_a:
                o = sides_a[k]
                check(s['material'] == o['material'] and s['uaxis'] == o['uaxis'] and s['vaxis'] == o['vaxis'],
                      f'an old face keeps its material and texture: {k} {s["material"]} {s["uaxis"]} vs {o["uaxis"]}')
            else:
                check(s['material'] == next(iter(sides_a.values()))['material'], f'the new face takes the block material: {s["material"]}')
    check(e.status()['undo'] == u0 + 1, f'one step of undo: {u0} -> {e.status()["undo"]}')
    check(text(e, B) == text_b, 'the block beside it is untouched')
    print(e.shot('1_cut'))
    ctrl(e, 'z')
    back = text(e, A)
    check(back and abs(G.volume(back) - whole_a) < 0.01, 'one Ctrl+Z gives the block back whole')

    # 2. two blocks, a cut along them on the front face, tilted, one side thrown away
    e.key('Escape')
    e.call(cmd='tool', name='select')
    e.settle(4)
    click3(e, (0, -64, 64))
    q = px(e, (320, -64, 64))[0]
    e.inp({'move': q}, {'wait': 3}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=8)
    e.settle(6)
    check(sorted(picked(e)) == sorted([A, B]), f'Shift+click adds the second block: {picked(e)}')
    e.click('brush:clip', frames=8)
    u0 = e.status()['undo']
    click3(e, (-96, -64, 64))
    click3(e, (96, -64, 64))
    c = cut_ui(e)
    check(c.get('stage') == 2 and c.get('pieces') == 2, f'a line on the front face cuts both blocks: {c}')
    # a drag up from the middle of the line tilts the cut
    m = px(e, (0, -64, 64))[0]
    e.inp({'move': m}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [m[0], m[1] - 40], 'frames': 12}}, {'wait': 3}, {'release': 'left'}, frames=8)
    e.settle(8)
    c = cut_ui(e)
    tilt = c.get('tilt') or 0
    check(abs(abs(tilt) - 15) < 0.01, f'the drag tilts the cut by one step of 15°: {tilt}')
    check(c.get('stage') == 2 and e.status()['undo'] == u0, 'tilting does not cut yet')
    print(e.shot('2_tilted'))
    # over the top part, then a click throws it away
    top = px(e, (0, -40, 128))[0]
    e.inp({'move': [top[0] + 5, top[1]]}, {'wait': 4}, {'move': top}, {'wait': 6}, frames=6)
    e.settle(6)
    over = cut_ui(e).get('over')
    check(over in ('left', 'right'), f'the pointer finds the half under it: {over}')
    print(e.shot('2_over'))
    e.inp({'click': 'left'}, frames=10)
    e.settle(8)
    parts = picked(e)
    texts = [text(e, i) for i in parts]
    check(len(parts) == 2 and all(texts), f'a click on a half keeps the other one of each block: {parts}')
    proper('tilted', texts)
    for t in texts:
        lo, hi = G.bounds(t)
        check(hi[2] < 128 - 1, f'the top part is gone: {lo} {hi}')
        slant = [s for s in G.sides(t) if 0.05 < abs(s['n'][1]) < 0.95]
        check(len(slant) == 1 and abs(math.degrees(math.acos(abs(slant[0]['n'][2]))) - 15) < 0.6,
              f'cut on a plane 15° off square: {[s["n"] for s in slant]}')
    planes = {tuple(round(x, 2) for x in s['n']) for t in texts for s in G.sides(t) if 0.05 < abs(s['n'][1]) < 0.95}
    check(len(planes) == 1, f'both blocks on the same plane: {planes}')
    check(e.status()['undo'] == u0 + 1, f'one step of undo for both: {u0} -> {e.status()["undo"]}')
    vols = [G.volume(t) for t in texts]
    check(all(0 < v < w for v, w in zip(sorted(vols), sorted([whole_a, whole_b]))), f'each kept part is smaller than its block: {vols}')
    e.key('Escape')
    e.key('Escape')
    e.call(cmd='camera', pos=[160, -700, 300], ang=[14, 90])
    e.settle(8)
    print(e.shot('2_kept'))

    # 3. saved and opened again; a draft build
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    saved = G.solids_of(open(path, encoding='utf-8', errors='replace').read())
    check(all(i in saved for i in parts), f'the saved map has the parts: {parts} in {len(saved)} solids')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    again = [text(e, i) for i in parts]
    check(all(again) and all(abs(G.volume(a) - v) < 0.05 for a, v in zip(again, vols)), 'opened again: the same parts')
    G.draft_build(e, F, check)
finally:
    e.stop()
F.finish()
