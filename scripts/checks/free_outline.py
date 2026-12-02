"""«Блок» → «По точкам», through real input.

- Two corners clicked and Esc: nothing made, the corners gone.
- An L clicked corner by corner on the ground (one wrong corner taken back with Backspace), the ghost
  follows the pointer, a click on the first corner closes it: the L stands as closed convex pieces whose
  volumes add up to the L's area times the card's height, from the ground up, one step of undo; a click on
  one piece picks them all; Ctrl+Z takes the whole L away, Ctrl+Y brings it back.
- Saved and opened again the pieces are there; a draft build goes through the compilers with no leak and
  no broken block. Frames are kept for looking at.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python free_outline.py
"""
import fixlib as F
import freegeo as G
from fixlib import check


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click3(e, p, frames=8):
    q = px(e, p)[0]
    e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': 'left'}, frames=frames)
    e.settle(6)


def hover3(e, p):
    q = px(e, p)[0]
    e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 6}, frames=6)
    e.settle(4)


def ctrl(e, k):
    e.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)
    e.settle(6)


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def picked(e):
    return e.call(cmd='brush', op='info')['ids']


def oui(e):
    return e.call(cmd='ui').get('outline') or {}


L = [(-256, -256, 0), (128, -256, 0), (128, -128, 0), (-128, -128, 0), (-128, 128, 0), (-256, 128, 0)]
AREA = 384 * 128 + 128 * 256

exe = F.setup()
e = F.Ed(exe, 'free_outline')
try:
    e.new_map('outline', size='small')
    e.call(cmd='camera', pos=[-60, -1000, 900], ang=[42, 90])
    e.settle(8)
    e.call(cmd='tool', name='block')
    e.settle(6)
    e.click('block:shape:outline', frames=8)
    e.settle(4)
    ui = e.call(cmd='ui')
    check(ui.get('outline') is not None, f'«По точкам» takes the outline: {ui.get("outline")}')
    check((ui.get('keys_now') or {}).get('state') == 'block_points', f'the key panel speaks of corners: {(ui.get("keys_now") or {}).get("rows")}')
    height = oui(e).get('height')
    u0 = e.status()['undo']

    # 0. two corners and Esc
    click3(e, L[0])
    click3(e, L[1])
    check(len(oui(e).get('points') or []) == 2, f'two corners put: {oui(e).get("points")}')
    e.key('Escape', frames=6)
    e.settle(4)
    check(not oui(e).get('points') and e.status()['undo'] == u0, f'Esc drops them, nothing made: {oui(e).get("points")}')

    # 1. the L
    for p in L[:4]:
        click3(e, p)
    click3(e, (0, 0, 0))
    check(len(oui(e).get('points') or []) == 5, f'a wrong corner too: {len(oui(e).get("points") or [])}')
    e.key('Backspace', frames=6)
    e.settle(4)
    check(len(oui(e).get('points') or []) == 4, f'Backspace takes it back: {len(oui(e).get("points") or [])}')
    click3(e, L[4])
    hover3(e, L[5])
    o = oui(e)
    check(o.get('pointer') is not None and [round(x) for x in o['pointer'][:2]] == list(L[5][:2]), f'the ghost corner follows the pointer: {o.get("pointer")}')
    print(e.shot('1_ghost'))
    click3(e, L[5])
    hover3(e, L[0])
    check(oui(e).get('closing') is True, f'over the first corner it offers to close: {oui(e)}')
    print(e.shot('1_close'))
    e.inp({'click': 'left'}, frames=10)
    e.settle(10)
    parts = picked(e)
    texts = [text(e, i) for i in parts]
    check(len(parts) >= 2 and all(texts), f'the L stands as pieces: {parts}')
    for t in texts:
        f = G.fault(t)
        check(f is None, f'every piece is a closed convex block: {f}')
    vol = sum(G.volume(t) for t in texts)
    check(abs(vol - AREA * height) < 1.0, f'the volumes add up to the L times the height: {vol} vs {AREA * height}')
    lo = [min(G.bounds(t)[0][k] for t in texts) for k in range(3)]
    hi = [max(G.bounds(t)[1][k] for t in texts) for k in range(3)]
    check([round(x) for x in lo] == [-256, -256, 0] and [round(x) for x in hi] == [128, 128, round(height)], f'from the ground up, corner to corner: {lo} {hi}')
    check(not any(G.inside(t, [0, 0, 64]) for t in texts), 'the inner corner of the L stays empty')
    check(e.status()['undo'] == u0 + 1, f'one step of undo: {u0} -> {e.status()["undo"]}')
    check(not oui(e).get('points'), 'the tool is ready for the next outline')
    e.key('Escape')
    e.call(cmd='tool', name='select')
    e.settle(4)
    click3(e, (-200, 0, height))
    check(sorted(picked(e)) == sorted(parts), f'a click on one piece picks the whole L: {picked(e)}')
    e.call(cmd='camera', pos=[-60, -800, 500], ang=[30, 90])
    e.settle(8)
    print(e.shot('1_done'))
    ctrl(e, 'z')
    check(all(text(e, i) is None for i in parts), 'one Ctrl+Z takes the whole L away')
    ctrl(e, 'y')
    check(all(text(e, i) for i in parts), 'Ctrl+Y brings it back')

    # 2. saved, opened again, built
    r = e.call(cmd='save')
    path = (r.get('path') if isinstance(r, dict) else None) or e.status().get('map')
    saved = G.solids_of(open(path, encoding='utf-8', errors='replace').read())
    check(all(i in saved for i in parts), f'the saved map has every piece: {parts} in {len(saved)}')
    e.call(cmd='open', path=path)
    e.wait_loaded()
    again = sum(G.volume(text(e, i) or '') for i in parts)
    check(abs(again - vol) < 0.5, f'opened again: the same pieces {again}')
    G.draft_build(e, F, check)
finally:
    e.stop()
F.finish()
