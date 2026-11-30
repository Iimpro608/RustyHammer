"""The light bar next to the «Свет» row covers none of the row's tiles: open the row, every light mode, at the
given interface scale. A wide bar on a narrow view goes under the row, so its rect must not touch the row's.
Usage: light_bar.py [scale]. Own sandbox scratchpad/sbbar, exe from WF_EXE (default lighttarget)."""
import json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from nmlib import Ed, check, finish

SB = nmlib.SB
nmlib.W = SB + '/sbbar'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wfbar.exe'
built = os.environ.get('WF_EXE', SB + '/lighttarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'bar{int(scale * 10)}'
W = nmlib.W
shutil.rmtree(nmlib.MAPS, ignore_errors=True)
nmlib.install_copy(built)
os.makedirs(W, exist_ok=True)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)


def meets(a, b):
    return a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click('newmap:time:night')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    ed.key('Escape')
    ed.click('group:light', frames=8)
    for k, name in ((1, 'fast'), (2, 'baked'), (0, 'flat')):
        q = ed.wait_rect('light:mode')
        w = (q[2] - q[0]) / 3
        ed.click_at(q[0] + w * (k + 0.5), (q[1] + q[3]) / 2, frames=10)
        time.sleep(1)
        ed.settle(6)
        u = ed.ui()
        view = u['view_rect']
        rs = u.get('rects') or {}
        bar = rs.get('light:bar')
        row = rs.get('group:row:light')
        tiles = {n: r for n, r in rs.items() if n.startswith('tool:') and row and meets(r, row)}
        hit = [n for n, r in tiles.items() if bar and meets(bar, r)]
        check(bar is not None and row is not None, f'[{name}] bar and row on screen: {bar} {row}')
        check(bar and row and not meets(bar, row) and not hit, f'[{name}] bar {bar} clear of the row {row} and its tiles {sorted(tiles)}: over {hit}')
        check(bar and bar[0] >= view[0] - 1 and bar[2] <= view[2] + 1 and bar[3] <= view[3] + 1, f'[{name}] bar {bar} inside the view {view}')
        print(ed.shot(f'bar_{name}'))
finally:
    ed.stop()
finish()
