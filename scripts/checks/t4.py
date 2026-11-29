"""Water through real input: a click on the river takes the whole body, «Уровень воды» dragged and typed moves every
top and keeps the bottoms (one undo step each), «Создать воду» draws a pool on the plateau (water on top, nodraw
elsewhere, preview while drawing), its size changes, it is deleted, and the warnings say where the edge hangs."""
import math, os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from terlib import *
import terrain_h as T

tag = sys.argv[1] if len(sys.argv) > 1 else 't4'
VMF = W + '/edit/rp_widowsfield_a1.vmf'
PRI = W + '/pristine'
for f in ('rp_widowsfield_a1.vmf', '.snapshot.vmf', '.snapshot.json'):
    shutil.copy2(f'{PRI}/{f}', f'{W}/edit/{f}')
for f in ('owner_edits.json',):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
orig = open(VMF, encoding='utf-8').read()


def water_boxes(text):
    out = {}
    for m in re.finditer(r'\n\tsolid\n\t\{\n\t\t"id" "(\d+)"\n.*?\n\t\}(?=\n)', text, re.S):
        s = m.group(0)
        if 'WATER' not in s.upper() or 'dispinfo' in s:
            continue
        pts = [tuple(map(float, p.split())) for p in re.findall(r'\(([^)]*)\)', ' '.join(re.findall(r'"plane" "([^"]*)"', s)))]
        mats = re.findall(r'"material" "([^"]*)"', s)
        out[int(m.group(1))] = ([min(p[k] for p in pts) for k in range(3)], [max(p[k] for p in pts) for k in range(3)], mats)
    return out


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 120:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            e.settle(4)
            if (e.ui().get('rects') or {}).get('report:ok'):
                e.click('report:ok')
            return s
        time.sleep(0.3)


def undo(e):
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)


def cmdk(e, text):
    e.inp({'key_down': 'Control'}, {'key': 'k'}, {'key_up': 'Control'}, frames=4)
    e.inp({'text': text}, frames=4)
    e.inp({'key': 'Enter'}, frames=8)


wb0 = water_boxes(orig)
RIVER = 7282
CX, CY, TOP = 13952.0, 1728.0, -215.0

e = Ed(tag)
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    rects = e.ui().get('rects') or {}
    cx, cy = max(r[2] for r in rects.values()) / 2, max(r[3] for r in rects.values()) / 2

    # 1. a click on the river takes the whole body
    e.call(cmd='camera', pos=[CX, CY, TOP + 700], ang=[89, 90])
    e.settle(20)
    e.inp({'move': [cx, cy]}, {'move': [cx + 1, cy]}, frames=4)
    check((e.ui().get('surface') or {}).get('kind') == 'water', f'the label says water under the cursor: {e.ui().get("surface")}')
    e.click_at(cx, cy, frames=8)
    w = e.call(cmd='water', op='info')
    body = w['ids']
    check(w['water'] and RIVER in body and len(body) == 99, f'a click takes the whole river: {len(body)} brushes, level {w["water"] and w["water"]["level"]}')
    check(e.rect('water:level') is not None, 'the card is the water card («Уровень воды»)')
    print('   warnings:', w['water']['warnings'], w['water']['open_at'][:6])
    e.call(cmd='camera', pos=[CX - 900, CY - 500, TOP + 160], ang=[12, 30])
    e.settle(20)
    print(e.shot('river_before'))

    # 2. level dragged: every top moves, bottoms stay, one undo step
    r = e.rect('water:level')
    x, y = (r[0] + r[2]) / 2, (r[1] + r[3]) / 2
    e.inp({'move': [x, y]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [x + 48, y], 'frames': 24}}, {'wait': 2}, {'release': 'left'}, frames=10)
    lv = e.call(cmd='water', op='info')['water']['level']
    check(lv > TOP + 10, f'dragging the level raised it: {lv}')
    print(e.shot('river_raised'))
    save(e)
    wb1 = water_boxes(open(VMF, encoding='utf-8').read())
    dz = lv - TOP
    moved = [i for i in body if abs(wb1[i][1][2] - (wb0[i][1][2] + dz)) < 0.01 and abs(wb1[i][0][2] - wb0[i][0][2]) < 0.01]
    check(len(moved) == len(body), f'all {len(body)} tops up by {dz:.0f}, bottoms kept: {len(moved)}')
    others = [i for i in wb0 if i not in body and wb1[i][:2] != wb0[i][:2]]
    check(not others, f'other water untouched: {others}')
    undo(e)
    save(e)
    check(open(VMF, encoding='utf-8').read() == orig, 'one Ctrl+Z puts the whole drag back, byte for byte')

    # 3. level typed
    r = e.rect('water:level')
    x, y = (r[0] + r[2]) / 2, (r[1] + r[3]) / 2
    e.inp({'move': [x, y]}, {'wait': 2}, {'click': 'left'}, frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, *[{'text': c} for c in '-240'], {'key': 'Enter'}, frames=10)
    lv = e.call(cmd='water', op='info')['water']['level']
    check(abs(lv + 240) < 0.01, f'typing -240 sets the level: {lv}')
    e.call(cmd='camera', pos=[CX - 900, CY - 500, TOP + 160], ang=[12, 30])
    e.settle(20)
    print(e.shot('river_lowered'))
    undo(e)
    check(abs(e.call(cmd='water', op='info')['water']['level'] - TOP) < 0.01, 'Ctrl+Z puts the typed level back')

    # 4. «Создать воду» on the plateau: preview, then the pool
    e.inp({'key': 'Escape'}, frames=4)
    C = (-5376.0, 12800.0)       # a dip about 30 units deep
    z = T.Terrain(VMF).height(*C)
    a = math.radians(50)
    e.call(cmd='camera', pos=[C[0] - 800 * math.cos(a), C[1], z + 800 * math.sin(a)], ang=[50, 0])
    e.settle(20)
    cmdk(e, 'Создать воду')
    check(e.ui()['water_draw']['drawing'], 'Ctrl+K «Создать воду» arms drawing')
    e.call(cmd='input', steps=[{'move': [cx - 120, cy - 60]}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [cx + 140, cy + 90], 'frames': 20}}, {'wait': 4}])
    e.settle(6)
    d = e.ui()['water_draw']
    check(d['start'] and d['cur'] and d['rim'] is not None, f'the rectangle follows the drag, level from its edge: {d["start"]} → {d["cur"]}, rim {d["rim"]}')
    rim = d['rim']
    print(e.shot('pool_preview'))
    e.inp({'release': 'left'}, frames=12)
    w = e.call(cmd='water', op='info')
    new = d['last'] if (d := e.ui()['water_draw']).get('last') else None
    check(w['water'] and len(w['ids']) == 1 and not e.ui()['water_draw']['drawing'], f'release makes the pool and selects it: {w["ids"]}, {e.ui()["water_draw"]}')
    pid = w['ids'][0]
    print('   pool warnings:', w['water']['warnings'])
    save(e)
    wb2 = water_boxes(open(VMF, encoding='utf-8').read())
    lo, hi, mats = wb2[pid]
    check(mats[0].upper() == 'WIDOWSFIELD/RIVER_WATER' and all(m.upper() == 'TOOLS/TOOLSNODRAW' for m in mats[1:]) and len(mats) == 6,
          f'water material on top, nodraw on the other five: {mats}')
    check(hi[2] - lo[2] >= 128 - 0.01, f'at least 128 deep: {hi[2] - lo[2]}')
    check(abs(hi[2] - round(rim)) < 0.01, f'level is the lowest point of the edge: {hi[2]} vs {rim:.1f}')
    check(not any('висит' in t for t in w['water']['warnings']), f'so no edge hangs: {w["water"]["warnings"]}')
    floor = min(h for h in (T.Terrain(VMF).height(lo[0] + (hi[0] - lo[0]) * i / 8, lo[1] + (hi[1] - lo[1]) * j / 8) for i in range(9) for j in range(9)) if h is not None)
    check(lo[2] < floor - 8, f'the bottom is under the deepest ground inside: {lo[2]} < {floor:.1f}')
    e.call(cmd='camera', pos=[C[0] - 420, C[1] - 300, z + 260], ang=[30, 35])
    e.settle(20)
    print(e.shot('pool_low'))
    # above the edge's lowest point the water spills: the card says where
    e.click('water:up', frames=8)
    e.click('water:up', frames=8)
    w = e.call(cmd='water', op='info')['water']
    check(abs(w['level'] - (hi[2] + 32)) < 0.01 and any('висит' in t for t in w['warnings']), f'+16 twice: level {w["level"]}, warnings {w["warnings"]}')
    print(e.shot('pool_spill'))

    # 5. size, then delete
    w0 = hi[0] - lo[0]
    r = e.rect('water:size_x')
    x, y = (r[0] + r[2]) / 2, (r[1] + r[3]) / 2
    e.inp({'move': [x, y]}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [x + 30, y], 'frames': 15}}, {'wait': 2}, {'release': 'left'}, frames=10)
    s = e.call(cmd='water', op='info')['water']['size']
    check(s and s[0] > w0 + 32, f'dragging the width made it wider: {w0} → {s}')
    print(e.shot('pool_wider'))
    e.click('water:delete', frames=10)
    gone = e.call(cmd='water', op='info')
    save(e)
    check(pid not in water_boxes(open(VMF, encoding='utf-8').read()) and not gone['ids'], 'the delete button removes the pool')
    hist = [h['label'] for h in e.call(cmd='history')['undo']]
    check(hist == ['Создать воду', 'Уровень воды', 'Уровень воды', 'Размер воды', 'Удалить браши'], f'five steps, nothing else: {hist}')
    for _ in range(5):
        undo(e)
    save(e)
    check(open(VMF, encoding='utf-8').read() == orig, 'Ctrl+Z ×5 gives the original file back')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
