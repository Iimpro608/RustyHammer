"""A road or a river drawn by points is changed only by its points, through real input.

- A road and a river laid on a fresh flat map. A click on a piece of the road takes the whole road.
- «Резать» from the tools: two clicks across the road's top draw the line, the tool says
  «Дорогу меняют её точками — выберите её и нажмите «Править точки»», shows no halves, Enter cuts nothing.
- «Отверстие»: a press on the road's top and a drag out says the same, Enter makes no hole.
- «Срезать угол»: a press on the top edge of a road piece and a drag across says the same, nothing is cut.
- The river picked the same way: «Резать» says «Реку меняют её точками…».
- Asked over the port directly (clip, bevel, shape_cut on a piece) the editor refuses with the same words.
- After all of it: no undo step was added, every piece of both is byte for byte as before, and the road still
  has its record with all its pieces.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python shape_cut_refused.py
"""
import fixlib as F
import freegeo as G
from fixlib import check

ROAD = 'Дорогу меняют её точками — выберите её и нажмите «Править точки»'
RIVER = 'Реку меняют её точками — выберите её и нажмите «Править точки»'


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click3(e, p, frames=8):
    q = px(e, p)[0]
    e.inp({'move': [q[0] + 6, q[1] + 4]}, {'wait': 3}, {'move': q}, {'wait': 4}, {'click': 'left'}, frames=frames)
    e.settle(6)


def text(e, i):
    ok, r = e.try_call(cmd='brush', op='text', brush=i)
    return r['text'] if ok else None


def picked(e):
    return sorted(e.call(cmd='brush', op='info')['ids'])


def ui(e):
    return e.call(cmd='ui') or {}


def tool(e, label):
    """A tool from the side bar, opening its group when it is folded."""
    for _ in range(3):
        if e.rect(f'tool:{label}'):
            break
        for g in ('group:build', 'group:more:build'):
            if e.rect(g) and not e.rect(f'tool:{label}'):
                e.click(g, frames=6)
    e.click(f'tool:{label}', frames=8)
    e.settle(4)


exe = F.setup()
e = F.Ed(exe, 'shape_cut_refused')
try:
    e.new_map('refused', size='small')
    e.key('Escape')
    road = e.call(cmd='shape', op='make', what='road', pts=[[-900, -300, 0], [-300, 0, 0], [300, 0, 0], [900, -300, 0]], width=192)
    river = e.call(cmd='shape', op='make', what='water', pts=[[-640, 900, 0], [0, 900, 0], [640, 900, 0]], width=256)
    check(road.get('record') and river.get('record'), f'a road and a river laid on the flat (records {road.get("record")}, {river.get("record")})')
    e.call(cmd='select', clear=True)
    e.call(cmd='brush', op='clear')
    e.settle(6)
    e.call(cmd='camera', pos=[0, -700, 600], ang=[40, 90])
    e.settle(10)

    def top_at(ids, x, y):
        tops = []
        for t in (text(e, i) for i in ids):
            if t:
                lo, hi = G.bounds(t)
                if lo[0] <= x <= hi[0] and lo[1] <= y <= hi[1]:
                    tops.append(hi[2])
        return max(tops) if tops else None
    # the flat ground is at 0: a road lies a few units over it, a river's surface about at it
    top = 4

    def unpick():
        # a press on the middle line of a road already picked puts a new point there: start from nothing picked
        e.call(cmd='tool', name='select')
        e.call(cmd='select', clear=True)
        e.call(cmd='brush', op='clear')
        e.settle(4)

    def pick_road():
        unpick()
        click3(e, (40, 70, top))

    # the road taken whole by a click on one of its pieces
    pick_road()
    road_ids = picked(e)
    top = top_at(road_ids, 40, 0) or top
    sel = e.call(cmd='shape', op='info').get('sel') or {}
    check(sel.get('what') == 'road' and road_ids == sorted(sel.get('ids') or []) and len(road_ids) > 1,
          f'a click on the road takes all of it: {len(road_ids)} pieces, record {sel.get("what")} {len(sel.get("ids") or [])}')
    before = {i: text(e, i) for i in road_ids}
    u0 = e.status()['undo']
    piece = max(road_ids, key=lambda i: G.bounds(before[i])[1][2])
    lo, hi = G.bounds(before[piece])
    cx, cy, cz = (lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, hi[2]
    print(f'   road piece {piece}: {lo} .. {hi}')

    # «Резать»: a line across the road's top
    tool(e, 'Резать')
    check(ui(e).get('tool_row') == 'tool.clip', f'«Резать» in hand: {ui(e).get("tool_row")}')
    click3(e, (cx, lo[1] + 8, cz))
    click3(e, (cx, hi[1] - 8, cz))
    c = ui(e).get('cutline') or {}
    print(e.shot('clip_road'))
    check(c.get('why') == ROAD and c.get('pieces') == 0, f'«Резать» on the road says how it is changed and shows no halves: {c.get("why")!r}, {c.get("pieces")}')
    e.key('Enter', frames=10)
    e.settle(8)
    check(e.status()['undo'] == u0, f'Enter cuts nothing: undo {e.status()["undo"]} (was {u0})')
    e.key('Escape', frames=6)
    e.key('Escape', frames=6)

    # «Отверстие»: a press on the road's top, a drag out
    pick_road()
    tool(e, 'Отверстие')
    a, b = px(e, (cx, cy, cz), (cx + 40, cy, cz))
    e.inp({'move': [a[0] + 5, a[1] + 5]}, {'wait': 3}, {'move': a}, {'wait': 4}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, {'release': 'left'}, frames=8)
    e.settle(8)
    s = ui(e).get('shape') or {}
    print(e.shot('hole_road'))
    check(s.get('why') == ROAD and s.get('preview', 0) == 0, f'«Отверстие» on the road says the same, no hole shown: {s.get("why")!r}, {s.get("preview")}')
    e.key('Enter', frames=10)
    e.settle(8)
    check(e.status()['undo'] == u0, f'and makes none: undo {e.status()["undo"]} {str(e.call(cmd="history"))[-400:]}')
    e.key('Escape', frames=6)
    e.key('Escape', frames=6)

    # «Срезать угол»: the top front edge of a piece, pressed and dragged across the top
    pick_road()
    tool(e, 'Срезать угол')
    a, b = px(e, (cx, lo[1], cz), (cx, lo[1] + 32, cz))
    e.inp({'move': [a[0] + 4, a[1] - 4]}, {'wait': 3}, {'move': a}, {'wait': 6}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, frames=4)
    e.settle(4)
    bv = ui(e).get('bevel') or {}
    print(e.shot('bevel_road'))
    e.inp({'release': 'left'}, frames=10)
    e.settle(8)
    bv2 = ui(e).get('bevel') or {}
    check(ROAD in (bv.get('why'), bv2.get('why')) and not bv.get('preview'), f'«Срезать угол» on the road says the same, no preview: {bv.get("why")!r} / {bv2.get("why")!r} (edge {bv.get("edge")})')
    check(e.status()['undo'] == u0, f'and cuts nothing: undo {e.status()["undo"]} {str(e.call(cmd="history"))[-400:]}')
    e.key('Escape', frames=6)
    e.key('Escape', frames=6)

    # the river: the same refusal in its own words
    unpick()
    click3(e, (40, 970, 0))
    river_ids = picked(e)
    rs = e.call(cmd='shape', op='info').get('sel') or {}
    check(rs.get('what') == 'water' and len(river_ids) >= 1, f'a click on the river takes it: {rs.get("what")} {len(river_ids)}')
    river_before = {i: text(e, i) for i in river_ids}
    if river_ids:
        rlo, rhi = G.bounds(river_before[river_ids[0]])
        rx = (rlo[0] + rhi[0]) / 2
        tool(e, 'Резать')
        click3(e, (rx, rlo[1] + 8, rhi[2]))
        click3(e, (rx, rhi[1] - 8, rhi[2]))
        c = ui(e).get('cutline') or {}
        print(e.shot('clip_river'))
        check(c.get('why') == RIVER and c.get('pieces') == 0, f'«Резать» on the river: {c.get("why")!r}, {c.get("pieces")}')
        e.key('Enter', frames=10)
        e.settle(8)
        e.key('Escape', frames=6)
        e.key('Escape', frames=6)

    # over the port directly, the same words
    pick_road()
    now = picked(e)
    piece = max(now, key=lambda i: G.bounds(text(e, i))[1][2])
    lo, hi = G.bounds(text(e, piece))
    cx, cy, cz = (lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, hi[2]
    for name, req in (('clip', dict(op='clip', lo=[cx, lo[1] - 8, cz], hi=[cx, hi[1] + 8, cz], ids=[piece])),
                      ('bevel', dict(op='bevel', brush=piece, **{'from': [[lo[0], lo[1], cz], [hi[0], lo[1], cz]]}, dist=16)),
                      ('shape_cut', dict(op='shape_cut', brush=piece, normal=[0, 0, 1], **{'from': [[cx - 16, cy - 16, cz], [cx + 16, cy - 16, cz], [cx + 16, cy + 16, cz], [cx - 16, cy + 16, cz]]}))):
        ok, r = e.try_call(cmd='brush', **req)
        check(not ok and ROAD in str(r), f'«{name}» over the port is refused in the same words: {r if not ok else "done"}')

    check(e.status()['undo'] == u0, f'no undo step was added by any of it: {e.status()["undo"]} (was {u0})')
    changed = [i for i, t in before.items() if text(e, i) != t]
    check(not changed, f'every road piece is byte for byte as before ({len(changed)} changed)')
    changed = [i for i, t in river_before.items() if text(e, i) != t]
    check(not changed, f'every river piece is byte for byte as before ({len(changed)} changed)')
    pick_road()
    sel = e.call(cmd='shape', op='info').get('sel') or {}
    check(sel.get('what') == 'road' and sorted(sel.get('ids') or []) == road_ids, f'the road keeps its record and all its pieces: {len(sel.get("ids") or [])} of {len(road_ids)}')
finally:
    e.stop()
F.finish()
