"""The light views leave the tools working: on the «Мини-замок» lesson map with a draft build, in «Ровный свет»,
«Как в игре (быстро)» and «Как в игре (запечённый)», through real input: pick a block by a click, move it by the
gizmo's arrow (and the moved block is drawn lit, not black and not with the light of its old place), sculpt the
ground, place a new block, select by a frame; the frame time while flying stays under a limit; switching the
views back and forth leaves no memory behind and no mesh errors in the log.

usage: world_light_tools.py [scale]       sandbox sbworldlt, ports 27930–27939"""
import json, math, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ['WF_CONTINUOUS'] = '1'
import nmlib
from nmlib import Ed, check, finish
import worldlib
from lessonlib import Lesson, install_lesson
import numpy as np
from PIL import Image

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'wlt{int(scale * 100)}'
nmlib.W = nmlib.SB + '/sbworldlt'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wfworldlt.exe'
nmlib.PORTS = range(27930, 27940)
shutil.rmtree(nmlib.W, ignore_errors=True)
nmlib.install_copy(os.environ.get('WF_EXE', nmlib.SB + '/worldtarget/release/rusty-hammer.exe'))
# «Мини-замок» left the editor's own lessons; its map is what this check stands on
install_lesson(nmlib.EXE, 'castle')
# frame limits off: the times are the editor's own
json.dump({'tour_done': True, 'fps_limit': 0, 'vsync': False, 'background_fps': 0}, open(nmlib.W + '/settings.json', 'w'))
os.makedirs(nmlib.W + '/lad/RustyHammer', exist_ok=True)
open(nmlib.W + '/lad/RustyHammer/help_seen', 'w').write('1')
MODES = ['Ровный', 'Быстрый', 'Запечённый']
# median frame while flying over the lesson map, ms; other editors share the card, «Ровный» alone ran 14–21
FLY_LIMIT = {'Ровный': 25.0, 'Быстрый': 25.0, 'Запечённый': 25.0}
# memory a round of view switches may keep, MB
MEM_GROWTH = 150.0
CAM = ([0, -1700, 800], [43, 90])


class _Shown:
    """A visible window: a hidden one is paced by the system and its frame times mean nothing."""
    def __getattr__(self, k):
        import subprocess
        return getattr(subprocess, k)

    @staticmethod
    def Popen(a, *x, **kw):
        import subprocess
        return subprocess.Popen([v for v in a if v != '--hidden'], *x, **kw)


nmlib.subprocess = _Shown()
ed = Ed(tag, {'WF_SOUND_VOLUME': '0'}, scale=scale)
Ed.check = lambda self, c, m: check(c, m)
L = Lesson.__new__(Lesson)
L.e, L.id, L.cam, L.notes = ed, 'castle', None, []
# the editor's own projection: the lesson helper's pinhole guess drifts sideways off the view's centre
L.px = lambda p: ed.call(cmd='house', op='screen', pts=[list(p)])['px'][0]


def rects():
    return (ed.ui() or {}).get('rects') or {}


def status():
    return ed.call(cmd='status')


def light():
    return status().get('light') or {}


def ground_z(x, y):
    h = ed.call(cmd='raycast', ground=True, **{'from': [x, y, 30000], 'dir': [0, 0, -1]}) or {}
    p = h.get('point')
    return p[2] if isinstance(p, list) and len(p) == 3 else 0.0


def brushes():
    return ed.call(cmd='brush', op='info')


def picked():
    """Bounds of the brush selection, or None."""
    b = brushes()
    return b.get('bounds') if b.get('selected') else None


def aim():
    ed.call(cmd='camera', pos=CAM[0], ang=CAM[1])
    ed.settle(10)
    L.cam = ed.call(cmd='camera')


def escape():
    ed.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)


def close_light():
    # the «Свет» row folded: in the game views the bar stays alone in the view's top right corner
    if rects().get('group:row:light'):
        L.click('group:light', frames=8)


def select_tool():
    for n in ('tool:Выбор', 'tool:Двигать'):
        if rects().get(n):
            return L.click(n, frames=6)
    return False


def light_bar():
    if not rects().get('light:mode'):
        L.click('group:light', frames=10)
    t0 = time.time()
    while not rects().get('light:mode') and time.time() - t0 < 20:
        time.sleep(0.2)
    return rects().get('light:mode')


def set_mode(k):
    q = light_bar()
    w = (q[2] - q[0]) / 3
    ed.inp({'move': [q[0] + w * (k + 0.5), (q[1] + q[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=8)
    t0 = time.time()
    while time.time() - t0 < 180:
        l = light()
        if not l.get('busy') and l.get('mode', '').startswith(('Ровный', 'Как в игре (быстро)', 'Как в игре (запечённый)')[k]):
            break
        time.sleep(0.3)
    ed.settle(10)
    time.sleep(0.8)


def make_block(a, b):
    if not rects().get('tool:Блок'):
        if not rects().get('group:more:build'):
            L.click('group:build')
        L.click('group:more:build', frames=6)
    L.click('tool:Блок')
    if rects().get('block:shape:box'):
        L.click('block:shape:box', frames=4)
    n0 = status().get('changed_brushes') or 0
    z = ground_z((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
    L.drag(L.px([a[0], a[1], z]), L.px([b[0], b[1], z]))
    ed.settle(10)
    escape()
    return (status().get('changed_brushes') or 0) - n0


def mean_at(img, p, r=6):
    # the shot is in the window's pixels, the projection in its logical ones: a scaled window differs
    k = img.shape[1] / LOGICAL_W
    x, y, r = int(p[0] * k), int(p[1] * k), int(r * k)
    a = img[max(0, y - r):y + r, max(0, x - r):x + r]
    return float(a.mean()) if a.size else 0.0


def frame(name):
    v = ed.ui().get('view_rect')
    ed.inp({'move': [v[0] + 4, v[3] - 4]}, frames=3)
    ed.settle(6)
    p = ed.shot(name)
    return np.asarray(Image.open(p).convert('L')).astype(np.float32)


def fly_ms():
    v = ed.ui()['view_rect']
    mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
    ed.call(cmd='perf', reset=True)
    ed.call(cmd='input', steps=[{'move': mid}, {'press': 'right'}, {'key_down': 'd'}, {'wait': 2}])
    time.sleep(2.5)
    p = ed.call(cmd='perf', reset=True)
    ed.call(cmd='input', steps=[{'key_up': 'd'}, {'release': 'right'}, {'wait': 3}])
    ed.settle(6)
    return p.get('ms_p50'), p


def slab_errors():
    return nmlib.log_text().count('Use-after-free')


def mem_mb():
    p = ed.call(cmd='perf')
    return p.get('private_mb') or p.get('ram_mb') or 0


table = []
try:
    L.start(*CAM)
    aim()
    # the main camera spans the whole window
    LOGICAL_W = status()['camera_view']['size'][0]
    # a block in the flat view, saved and built: the baked view has the build's light on it
    check(make_block([-300, -560], [-160, -420]) == 1, 'a block drawn with «Блок»')
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    t0 = time.time()
    while time.time() - t0 < 60 and status().get('unsaved'):
        time.sleep(0.3)
    ed.call(cmd='compile', op='start', mode='draft')
    t0 = time.time()
    while time.time() - t0 < 600:
        j = ed.call(cmd='compile', op='status').get('job') or {}
        if j and not j.get('running', True):
            break
        time.sleep(1)
    check(j.get('exit') == 0, f'draft build: exit {j.get("exit")}, error {j.get("error")}')
    escape()
    aim()
    def centre_top(bb):
        lo, hi = bb
        return [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, hi[2]]

    def undo():
        ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
        ed.settle(10)

    def pick(at):
        escape()
        close_light()
        select_tool()
        L.tap(L.px(at))
        return picked()

    # the block as built: picked by a click from the start view
    BLOCK = [-230, -490, ground_z(-230, -490) + 64]
    bb = pick(BLOCK)
    check(bb is not None, f'the built block is picked by a click: {bb}')
    if bb:
        BLOCK = centre_top(bb)
    escape()
    slab0 = slab_errors()
    for k, name in enumerate(MODES):
        set_mode(k)
        aim()
        row = {'mode': name, 'status': light().get('status'), 'view': ed.ui().get('view_rect')}
        close_light()
        if k:
            # the bar kept alone stays clear of the middle of the view, where the blocks are
            bar, v = rects().get('light:bar'), ed.ui().get('view_rect')
            check(bar is not None and bar[1] < v[1] + 0.15 * (v[3] - v[1]), f'{name}: with «Свет» folded the light bar stays at the top of the view: {bar} in {v}')
        before = frame(f'{name}_view')
        bb = pick(BLOCK)
        check(bb is not None, f'{name}: a click on the block picks it: {bb}')
        frame(f'{name}_picked')
        # moved by the X arrow of the gizmo
        h = ed.ui().get('handles') or {}
        moved = None
        if bb and h.get('centre') and h.get('tips'):
            c, tx = h['centre'], h['tips'][0]
            p0 = [c[0] + (tx[0] - c[0]) * 0.85, c[1] + (tx[1] - c[1]) * 0.85]
            ux, uy = tx[0] - c[0], tx[1] - c[1]
            n = math.hypot(ux, uy) or 1
            ed.inp({'move': p0}, frames=3)
            ed.inp({'press': 'left'}, {'drag': {'to': [p0[0] + ux / n * 120, p0[1] + uy / n * 120], 'ms': 300}}, frames=2)
            ed.inp({'release': 'left'}, frames=8)
            ed.settle(10)
            nb = picked()
            if nb and abs(nb[0][0] - bb[0][0]) > 30:
                moved = nb
        check(moved is not None, f'{name}: the gizmo arrow moves the block: {bb} -> {moved}')
        escape()
        # the light follows the edit once it settles
        time.sleep(1.5)
        t0 = time.time()
        while light().get('busy') and time.time() - t0 < 30:
            time.sleep(0.3)
        aim()
        after = frame(f'{name}_moved')
        if moved:
            at = L.px(centre_top(moved))
            bar = rects().get('light:bar')
            check(not bar or not (bar[0] <= at[0] <= bar[2] and bar[1] <= at[1] <= bar[3]), f'{name}: the moved block is not under the light bar: {at} {bar}')
            lit_new, lit_old = mean_at(after, at), mean_at(before, L.px(BLOCK))
            row['block_before'], row['block_after'] = round(lit_old, 1), round(lit_new, 1)
            check(12 < lit_new < 250 and lit_new > 0.4 * lit_old, f'{name}: the moved block is drawn lit: {lit_new:.0f} against {lit_old:.0f} before the move')
            undo()
            back = pick(BLOCK)
            check(back is not None and abs(back[0][0] - bb[0][0]) < 2, f'{name}: Ctrl+Z puts the block back: {back}')
            escape()
        # sculpt
        if not rects().get('tool:Лепить'):
            L.click('group:ground')
        L.click('tool:Лепить')
        L.click('terrain:brush:raise', frames=4)
        g0 = ground_z(300, -300)
        L.stroke([[300, -300, g0], [320, -300, g0], [300, -300, g0]], hold=600)
        g1 = ground_z(300, -300)
        check(g1 > g0 + 4, f'{name}: «Лепить» raises the ground: {g0:.0f} -> {g1:.0f}')
        escape()
        frame(f'{name}_sculpted')
        if g1 > g0 + 4:
            undo()
        # place a block
        n0 = brushes().get('brushes')
        made = make_block([200, -700], [320, -580]) == 1
        check(made, f'{name}: «Блок» places a block')
        frame(f'{name}_placed')
        # select by a frame around both blocks, tops included
        close_light()
        select_tool()
        a, b = L.px([480, -900, 0]), L.px([-480, -150, 0])
        # a wide side panel (large interface) can cover that corner: the frame starts inside the view
        v = ed.ui().get('view_rect')
        a = [min(a[0], v[2] - 24), min(a[1], v[3] - 24)]
        b = [max(b[0], v[0] + 24), max(b[1], v[1] + 24)]
        print(f'     {name}: view {v}, frame {a} -> {b}', flush=True)
        bar = rects().get('light:bar')
        check(not bar or not (bar[0] <= a[0] <= bar[2] and bar[1] <= a[1] <= bar[3]), f'{name}: the frame starts on the map, not on the light bar: {a} {bar}')
        ed.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': 16}}, {'wait': 3}, {'release': 'left'}, frames=10)
        n = brushes().get('selected') or 0
        check(n >= 2, f'{name}: a frame selects the blocks: {n}')
        frame(f'{name}_framed')
        escape()
        if made:
            undo()
        check(brushes().get('brushes') == n0, f'{name}: back to the blocks it started with: {brushes().get("brushes")} of {n0}')
        aim()
        ms, p = fly_ms()
        row['fly_p50'], row['fly_p99'] = ms, p.get('ms_p99')
        check(ms is not None and ms <= FLY_LIMIT[name], f'{name}: median frame flying {ms} ms (limit {FLY_LIMIT[name]})')
        table.append(row)
    # back and forth: memory and mesh errors
    m0 = mem_mb()
    for _ in range(3):
        for k in (2, 1, 0):
            set_mode(k)
    m1 = mem_mb()
    check(m1 - m0 < MEM_GROWTH, f'three rounds of view switches keep {m1 - m0:.0f} MB (at most {MEM_GROWTH})')
    check(slab_errors() == slab0, f'no mesh errors in the log while the views worked: {slab_errors() - slab0}')
finally:
    ed.stop()

print(json.dumps(table, ensure_ascii=False, indent=1))
if not nmlib.FAILS:
    worldlib.tidy(nmlib.W)
finish()
sys.exit(1 if nmlib.FAILS else 0)
