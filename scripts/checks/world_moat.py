"""A moat on the «Мини-замок» lesson map, through real input in its own sandbox (scratchpad/sbworldmt):
the «Канава» stamp digs below the map's floor, «Вода» fills it, Ctrl+S, «Собрать» → «Черновик». The built
map must have the water (water leaves, LUMP_LEAFWATERDATA, faces with the water material) and the dug ground
must be lit like the ground around it, not black; the saved map keeps its own floor.
With --map <folder with a .vmf>: a copy of that map instead, only built («Собрать» → «Черновик»).
usage: world_moat.py [scale] [--map <folder>]"""
import os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import nmlib
from nmlib import Ed, check, finish
import bsp_moat
import worldlib
from lessonlib import Lesson, install_lesson

args = sys.argv[1:]
src = None
if '--map' in args:
    i = args.index('--map')
    src = args[i + 1]
    del args[i:i + 2]
scale = float(args[0]) if args else 1.0
tag = f'wm{int(scale * 10)}' + ('own' if src else '')
nmlib.W = nmlib.SB + '/sbworldmt'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wfworldmt.exe'
nmlib.PORTS = range(27930, 27940)
shutil.rmtree(nmlib.W, ignore_errors=True)
nmlib.install_copy(os.environ.get('WF_EXE', nmlib.SB + '/worldtarget/release/rusty-hammer.exe'))
# «Мини-замок» left the editor's own lessons; its map is what this check stands on
install_lesson(nmlib.EXE, 'castle')
open(nmlib.W + '/settings.json', 'w').write('{"tour_done": true}')
os.makedirs(nmlib.W + '/lad/RustyHammer', exist_ok=True)
open(nmlib.W + '/lad/RustyHammer/help_seen', 'w').write('1')
QUIET = {'WF_SOUND_VOLUME': '0'}
# dug ground under the floor must be at least this bright against the undug ground
LIT = 0.5


def shell_floor(text):
    """Top of the widest all-nodraw box of the world: the floor the ground stands on."""
    best = None
    for m in re.finditer(r'\tsolid\s*\{\s*"id" "\d+"(.*?)\n\t\}', text, re.S):
        body = m.group(1)
        mats = set(re.findall(r'"material" "([^"]*)"', body))
        if 'dispinfo' in body or {x.upper() for x in mats} != {'TOOLS/TOOLSNODRAW'}:
            continue
        pts = [tuple(map(float, p.split())) for p in re.findall(r'\(([-\d. e]+)\)', ' '.join(re.findall(r'"plane" "([^"]*)"', body)))]
        lo = [min(p[k] for p in pts) for k in range(3)]
        hi = [max(p[k] for p in pts) for k in range(3)]
        area = (hi[0] - lo[0]) * (hi[1] - lo[1])
        if best is None or area > best[0] or (area == best[0] and hi[2] < best[1]):
            best = (area, hi[2])
    return best and best[1]


def solid_boxes(text, want):
    """(lo, hi) of the solids with ids in `want`, or of every water solid when `want` is None."""
    out = []
    for m in re.finditer(r'\tsolid\s*\{\s*"id" "(\d+)"(.*?)\n\t\}', text, re.S):
        sid, body = int(m.group(1)), m.group(2)
        if want is not None and sid not in want:
            continue
        if want is None and not any('water' in x.lower() for x in re.findall(r'"material" "([^"]*)"', body)):
            continue
        pts = [tuple(map(float, p.split())) for p in re.findall(r'\(([-\d. e]+)\)', ' '.join(re.findall(r'"plane" "([^"]*)"', body)))]
        out.append(([min(p[k] for p in pts) for k in range(3)], [max(p[k] for p in pts) for k in range(3)]))
    return out


def around(boxes, pad):
    lo = [min(b[0][k] for b in boxes) - pad for k in range(3)]
    hi = [max(b[1][k] for b in boxes) + pad for k in range(3)]
    return lo, hi


def build(ed):
    ed.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
    ed.click('tool:Собрать', frames=10)
    ed.wait_rect('build:go')
    ed.click('build:mode:draft', frames=4)
    # the window settles into place over a few frames: a click that came too early is given again
    for _ in range(3):
        a = ed.wait_rect('build:go')
        time.sleep(0.5)
        if ed.rect('build:go') != a:
            continue
        t_go = time.time()
        ed.click('build:go', frames=10)
        t0 = time.time()
        while time.time() - t0 < 5 and not ed.call(cmd='compile', op='status').get('job'):
            time.sleep(0.3)
        if ed.call(cmd='compile', op='status').get('job'):
            break
    # the floor search runs in the build's own thread: the job is there as soon as the click is
    check(time.time() - t_go < 3, f'the build window shows the job at once: {time.time() - t_go:.1f} s after the click')
    t0, job = time.time(), {}
    while time.time() - t0 < 900:
        job = ed.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running', True):
            break
        if not job and time.time() - t0 > 30:
            break
        time.sleep(1)
    ed.shot('built')
    check(job.get('exit') == 0 and not job.get('error'), f'draft build finished: exit {job.get("exit")}, error {job.get("error")}')
    said = [l for l in nmlib.log_text().splitlines() if 'дно карты для сборки' in l]
    check(any('Lowered' in l for l in said), f'the build lowered the floor in its copy: {said[-1:]}')
    note = (job.get('shown') or {}).get('note') or ''
    check('дно опущено' in note and ed.rect('job:note'), f'the finished window says the floor was lowered, outside «Подробности»: {note!r}')
    return ((job.get('finished') or {}).get('out') or '').replace('\\', '/')


def area_build(ed, box):
    """An area build of the moat: the floor is lowered, then the area is cut from that copy."""
    n = len([l for l in nmlib.log_text().splitlines() if 'дно карты для сборки' in l])
    # the player starts inside the cut, beside the moat
    r = ed.call(cmd='compile', op='start', mode='area', box=box, spawn=[0, -500, 100])
    check(r.get('started'), f'area build started: {r}')
    t0, job = time.time(), {}
    while time.time() - t0 < 600:
        job = ed.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running', True):
            break
        time.sleep(1)
    a = job.get('area') or {}
    check(job.get('exit') == 0 and a.get('solids', 0) > 0, f'area build finished: exit {job.get("exit")}, cut {a}, error {job.get("error")}')
    ed.settle(6)
    ed.shot('area_built')
    shown = (job.get('shown') or {}).get('area')
    want = f'В области блоков {a.get("solids")}, вещей {a.get("entities")}'
    check(shown == want and a.get('solids', 0) > 0 and ed.rect('job:area'), f'the window shows the cut: {shown!r}')
    said = [l for l in nmlib.log_text().splitlines() if 'дно карты для сборки' in l][n:]
    check(any('Lowered' in l for l in said), f'the area build lowered the floor too: {said}')
    return ((job.get('finished') or {}).get('out') or '').replace('\\', '/')


def end():
    if not nmlib.FAILS:
        # a pass keeps only the shots and logs
        worldlib.tidy(nmlib.W)
    finish()
    sys.exit(0)


def proof(out, floor, moat):
    """`moat`: the water's own box; water and dug ground elsewhere in the map do not count."""
    check(out.startswith(nmlib.W + '/out/') and os.path.exists(out), f'built inside the sandbox: {out}')
    if not os.path.exists(out):
        return
    vlog = os.path.join(os.path.dirname(out), 'vbsp.log')
    check(os.path.exists(vlog) and 'leaked' not in open(vlog, encoding='latin1').read().lower(), 'vbsp: no leak')
    print('  moat box:', moat)
    w = bsp_moat.water(out, around([moat], 1))
    print('  water:', w)
    check(w['water_leaves'] > 0 and w['volumes'] > 0, f'water volume in the moat: {w["water_leaves"]} water leaves of {w["volumes"]} water volume(s), {w["leafwaterdata"]} in the map')
    check(w['water_faces'] > 0 and any(not m.lower().endswith('_beneath') for m in w['materials']), f'water surface drawn in the moat: {w["water_faces"]} faces {w["materials"]}')
    lux = bsp_moat.ground_light(out)
    # the dug ground under the water and a little past its edge
    b = bsp_moat.bands(lux, floor, around([moat], 128))
    print('  ground light:', b)
    bsp_moat.picture(lux, f'{nmlib.SHOTS}/{tag}_lightmap.png')
    flat, deep = b.get('flat'), b.get('dug_below_floor')
    check(deep is not None and deep['n'] > 30, f'the moat is dug below the map\'s floor ({floor}): {deep and deep["n"]} luxels')
    if flat and deep:
        check(deep['mean'] >= LIT * flat['mean'], f'the moat is lit: mean {deep["mean"]} against {flat["mean"]} around it (at least {LIT}×)')
        check(deep['black'] < 0.05, f'the moat is not black: {deep["black"] * 100:.1f}% black luxels')


if src:
    vmf = next(f for f in os.listdir(src) if f.endswith('.vmf'))
    dst = nmlib.MAPS + '/' + os.path.basename(os.path.normpath(src))
    os.makedirs(dst)
    for f in os.listdir(src):
        if f.endswith(('.vmf', '.rhproj')):
            shutil.copy2(os.path.join(src, f), dst)
    path = dst + '/' + vmf
    before = open(path, 'rb').read()
    floor = shell_floor(before.decode('utf-8', 'replace'))
    ed = Ed(tag, QUIET, args=(path,), scale=scale)
    try:
        ed.wait_loaded()
        ed.settle(20)
        ed.shot('opened')
        out = build(ed)
    finally:
        ed.stop()
    check(open(path, 'rb').read() == before, 'the build leaves the map file as it was')
    waters = solid_boxes(before.decode('utf-8', 'replace'), None)
    check(bool(waters), f'the map has water: {len(waters)} pieces')
    proof(out, floor, around(waters, 0))
    end()

ed = Ed(tag, QUIET, scale=scale)
Ed.check = lambda self, c, m: check(c, m)
L = Lesson.__new__(Lesson)
L.e, L.id, L.cam, L.notes = ed, 'castle', None, []
path, aout = None, None
try:
    # the moat at (0, -850) in the middle of the view, clear of the lesson card at the bottom
    L.start([0, -1700, 800], [43, 90])
    path = ed.app().get('map')
    floor = shell_floor(open(path, encoding='utf-8').read())
    check(floor is not None, f'the lesson map has a floor under its ground: {floor}')

    def ground_z(x, y):
        h = ed.call(cmd='raycast', ground=True, **{'from': [x, y, 30000], 'dir': [0, 0, -1]}) or {}
        p = h.get('point')
        return p[2] if isinstance(p, list) and len(p) == 3 else 0.0

    L.click('group:ground')
    L.click('tool:Лепить')
    L.click('terrain:brush:stamp', frames=4)
    L.click('terrain:stamp:ditch', frames=4)
    # one stamp digs about 40 deep; a beginner after a deeper moat clicks again on the same spot
    for _ in range(4):
        L.tap(L.px([0, -850, 0]))
        ed.settle(10)
    low = min(ground_z(x, -850) for x in range(-400, 401, 50))
    check(low < floor, f'«Канава» digs below the floor: {low:.0f} under {floor}')
    L.click('tool:Вода', frames=6)
    L.drag(L.px([-300, -950, ground_z(-300, -950)]), L.px([300, -750, ground_z(300, -750)]))
    ed.settle(10)
    wi = ed.call(cmd='water', op='info')
    check(wi.get('water') is not None, 'the water is made and selected')
    made = set(int(i) for i in wi.get('ids') or [])
    ed.call(cmd='camera', pos=[0, -1500, 400], ang=[25, 90])
    ed.settle(20)
    ed.shot('moat')
    ed.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='status').get('unsaved'):
        time.sleep(0.3)
    saved = open(path, 'rb').read()
    out = build(ed)
    made_boxes = solid_boxes(saved.decode('utf-8', 'replace'), made)
    if made_boxes:
        # the area build publishes under the same name and logs: the full one is proved first
        proof(out, floor, around(made_boxes, 0))
        out = None
        lo, hi = around(made_boxes, 512)
        aout = area_build(ed, [lo[0], lo[1], -1024, hi[0], hi[1], 1024])
finally:
    ed.stop()

check(open(path, 'rb').read() == saved, 'the build leaves the map file as it was')
check(shell_floor(saved.decode('utf-8', 'replace')) == floor, 'the saved map keeps its own floor')
moat = solid_boxes(saved.decode('utf-8', 'replace'), made)
check(len(moat) == len(made) > 0, f'the new water is in the saved map: {len(moat)} of {made}')
if moat:
    if out:
        proof(out, floor, around(moat, 0))
    if aout:
        print('area build:')
        proof(aout, floor, around(moat, 0))
end()
