"""«Блоки друг в друге» on a copy of a real map, by real input: what the mode finds, «Исправить всё» in one step, and
the proof that nothing a player sees changed — shots from the same cameras before and after, a draft build of the
map before and after (sandbox only: WF_INSTALL_DIR keeps it out of the game), the BSP counted, and rays from points
in the open around the blocks meeting the same material at the same distance in both builds.

The map is copied under an ASCII name with its packs list and its content folder; the packs it names are copied
into the sandbox's own packs folder (read only from the owner's), so its materials are found.

usage: python opt_overlap_map.py <map.vmf> [scale]   (env WF_EXE: the editor to run)"""
import glob, json, math, os, random, re, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
import bspray
from assetslib import check

src = sys.argv[1]
scale = float(sys.argv[2]) if len(sys.argv) > 2 else 1.0
tag = f'ovm{int(scale * 100)}'
SB = os.environ.get('RH_OVERLAP_SB', 'C:/Users/user/AppData/Local/Temp/tmp/s/445744936329/scratchpad/optcut/sbmap')
A.W = SB
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
# 27781–28280 can be held by the system's excluded ranges (Hyper-V); this range is outside them
A.PORTS = range(29140, 29160)
A.BUILT = os.environ.get('WF_EXE') or 'C:/Users/user/Desktop/RustyHammer/target-c2/debug/rusty-hammer.exe'
A.EXE = A.W + '/bin/wfoverlapmap.exe'
PACKS = os.path.join(os.environ['USERPROFILE'], 'Documents', 'RustyHammer', 'packs')
for d in ('maps', 'lad', 'install', 'cmp'):
    shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
os.makedirs(A.SHOTS, exist_ok=True)
name = 'owner'
mdir = f'{A.MAPS}/{name}'
os.makedirs(mdir)
vmf = f'{mdir}/{name}.vmf'
shutil.copyfile(src, vmf)
base = os.path.splitext(src)[0]
packs = json.load(open(base + '.packs.json', encoding='utf-8')) if os.path.exists(base + '.packs.json') else {'packs': []}
shutil.copyfile(base + '.packs.json', f'{mdir}/{name}.packs.json') if os.path.exists(base + '.packs.json') else None
if os.path.isdir(os.path.join(os.path.dirname(src), 'content')):
    shutil.copytree(os.path.join(os.path.dirname(src), 'content'), f'{mdir}/content')
want = {p['uid'] for p in packs['packs']}
for pj in glob.glob(f'{PACKS}/*/pack.json'):
    uid = json.load(open(pj, encoding='utf-8')).get('uid')
    if uid in want or any(u.startswith(str(uid)) for u in want):
        dst = f'{A.W}/packs/{os.path.basename(os.path.dirname(pj))}'
        if not os.path.isdir(dst):
            shutil.copytree(os.path.dirname(pj), dst)
A.install_copy(A.BUILT)
SIZE = '2560x1440' if scale > 1.2 else None
EXTRA = {'WF_SCALE': str(scale), 'WF_INSTALL_DIR': A.W + '/install'}
orig = open(vmf, 'rb').read()


def ovl(e):
    return e.call(cmd='opt', op='overlap')


def wait_scan(e, timeout=300):
    t0 = time.time()
    o = {}
    while time.time() - t0 < timeout:
        o = ovl(e)
        if o.get('scanned') and not o.get('busy') and o.get('rev') == o.get('now'):
            return o
        e.settle(3)
    return o


def to_opt_mode(e):
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    if not e.rects().get('opt:overlap:scan'):
        e.click('seg:Оптимизация', frames=6)
    return e.call(cmd='ui').get('work_mode')


def detail_box(text):
    lo, hi = [1e9] * 3, [-1e9] * 3
    for ent in re.finditer(r'"classname" "func_detail"(.*?)\n\}', text, re.S):
        for m in re.finditer(r'"plane" "\(([^)]*)\) \(([^)]*)\) \(([^)]*)\)"', ent.group(1)):
            for g in m.groups():
                v = [float(x) for x in g.split()]
                for k in range(3):
                    lo[k], hi[k] = min(lo[k], v[k]), max(hi[k], v[k])
    return lo, hi


def look_at(eye, at):
    dx, dy, dz = at[0] - eye[0], at[1] - eye[1], at[2] - eye[2]
    return [round(math.degrees(math.atan2(-dz, math.hypot(dx, dy))), 1), round(math.degrees(math.atan2(dy, dx)), 1)]


def build(e, label):
    e.key('F9', frames=8)
    e.click('build:mode:draft', frames=4)
    e.click('build:go', frames=8)
    t0 = time.time()
    j = {}
    while time.time() - t0 < 3600:
        j = e.call(cmd='compile', op='status')['job'] or {}
        if j and not j.get('running', True):
            break
        time.sleep(2)
    ok = j.get('exit') == 0 and not j.get('error')
    check(ok, f'{label}: draft build exit {j.get("exit")} {j.get("error")} in {time.time() - t0:.0f} s')
    e.key('Escape', frames=6)
    bsps = sorted(glob.glob(f'{mdir}/**/*.bsp', recursive=True) + glob.glob(f'{A.W}/install/*.bsp'), key=os.path.getmtime)
    raw = [b for b in bsps if '.rh_build' not in b.replace('\\', '/')]
    if not raw:
        check(False, f'{label}: a BSP was written')
        return None
    os.makedirs(f'{A.W}/cmp', exist_ok=True)
    out = f'{A.W}/cmp/{label}.bsp'
    shutil.copyfile(raw[-1], out)
    log = '\n'.join(open(p, encoding='utf-8', errors='replace').read() for p in glob.glob(f'{mdir}/out/*.log'))
    check('leaked' not in log.lower(), f'{label}: the build did not leak')
    return out


lo, hi = detail_box(orig.decode('utf-8', 'replace'))
mid = [(lo[k] + hi[k]) / 2 for k in range(3)]
VIEWS = {
    'whole': ([lo[0] - 500, lo[1] - 500, hi[2] + 900], mid),
    'corner': ([-2560, 1080, 200], [-2730, 850, 20]),
    'floor': ([-1760, -1250, 220], [-2000, -1000, 18]),
}
LUMPS = {'faces': (7, 56), 'vertexes': (3, 12), 'planes': (1, 20), 'brushes': (18, 12), 'brushsides': (19, 8), 'leafs': (10, 32)}

e = A.Ed(tag, args=[vmf], scale=scale, size=SIZE, extra_env=EXTRA)
nums = {}
try:
    e.wait_loaded(timeout=900)
    e.key('Escape', frames=6)
    check(to_opt_mode(e) == 'opt', 'Alt+7 → «Оптимизация»')
    t0 = time.time()
    s = {}
    while time.time() - t0 < 120:
        s = e.call(cmd='opt', op='summary')
        if s.get('counts') and not s.get('busy'):
            break
        e.settle(5)
    print('  summary:', s.get('counts'), '|', s['plain']['text'], '|', s['plain']['more'])
    e.click('opt:do:opt.overlap', frames=6)
    o = wait_scan(e)
    kinds = {k['what']: (k['count'], k['fixable']) for k in o.get('kinds', [])}
    print('  overlap kinds (count, can fix):', kinds, 'left:', o.get('left'), f'{o.get("ms")} ms')
    check(o.get('fixable', 0) > 0, f'the mode recommends something on this map: {o.get("fixable")} places')
    nums['before'] = {'kinds': kinds, 'left': o.get('left'), 'brushes': e.call(cmd='status').get('brushes')}
    e.call(cmd='opt', op='hidden_scan')
    for _ in range(200):
        h = e.call(cmd='opt', op='hidden')
        if h.get('scanned') and not h.get('busy'):
            break
        e.settle(3)
    print(f'  «Невидимые грани»: offers {h.get("count")}, behind other blocks {h.get("compiler")}')
    e.settle(8)
    check(True, 'shot ' + e.shot('0_panel'))
    for v, (eye, at) in VIEWS.items():
        e.call(cmd='camera', pos=eye, ang=look_at(eye, at))
        e.settle(30)
        time.sleep(1.0)
        check(True, 'shot ' + e.shot(f'before_{v}'))
    b0 = build(e, 'before')
    to_opt_mode(e)
    u0 = e.call(cmd='status').get('undo')
    e.click('opt:overlap:everything', frames=10)
    o = wait_scan(e)
    check(e.call(cmd='status').get('undo') == (u0 or 0) + 1, '«Исправить всё» is one undo step')
    print('  done:', o.get('note'))
    left = [f for f in o.get('found', []) if f['fix'] != 'keep']
    check(not left, f'nothing fixable is left: {len(left)}')
    nums['after'] = {'kinds': {k['what']: (k['count'], k['fixable']) for k in o.get('kinds', [])}, 'brushes': e.call(cmd='status').get('brushes'), 'note': o.get('note')}
    e.settle(8)
    check(True, 'shot ' + e.shot('0_panel_fixed'))
    for v, (eye, at) in VIEWS.items():
        e.call(cmd='camera', pos=eye, ang=look_at(eye, at))
        e.settle(30)
        time.sleep(1.0)
        check(True, 'shot ' + e.shot(f'after_{v}'))
    e.ctrl('s')
    for _ in range(100):
        if not e.unsaved():
            break
        time.sleep(0.1)
    check(not e.unsaved(), 'Ctrl+S saved')
    b1 = build(e, 'after')
finally:
    e.stop()
print('  numbers:', json.dumps(nums, ensure_ascii=False))

# reopen: what was saved is what was fixed
e = A.Ed(tag + 'b', args=[vmf], scale=scale, size=SIZE, extra_env=EXTRA)
try:
    e.wait_loaded(timeout=900)
    e.key('Escape', frames=6)
    to_opt_mode(e)
    e.click('opt:overlap:scan', frames=6)
    o = wait_scan(e)
    left = [f for f in o.get('found', []) if f['fix'] != 'keep']
    check(not left, f'after reopening nothing fixable is left: {len(left)}')
finally:
    e.stop()

if b0 and b1:
    ba, bb = bspray.Bsp(b0), bspray.Bsp(b1)
    for k, (i, size) in LUMPS.items():
        print(f'  {k}: {ba.count(i, size)} → {bb.count(i, size)}')
    fa, fb = ba.drawn_faces(), bb.drawn_faces()
    print(f'  drawn faces: {len(fa)} → {len(fb)}')
    check(len(fb) < len(fa), f'fewer drawn faces: {len(fa)} → {len(fb)}')
    solid = bspray.brushes(ba)
    rnd = random.Random(7)
    eyes = []
    while len(eyes) < 120:
        p = (rnd.uniform(lo[0] - 128, hi[0] + 128), rnd.uniform(lo[1] - 128, hi[1] + 128), rnd.uniform(lo[2] + 20, hi[2] + 160))
        if not bspray.in_brush(solid, p):
            eyes.append(p)
    dirs = bspray.directions(300)
    t0 = time.time()
    ha, hb = bspray.first_hits(fa, eyes, dirs), bspray.first_hits(fb, eyes, dirs)
    diff = [i for i, (x, y) in enumerate(zip(ha, hb)) if x[0] != y[0] or (x[1] is not None and y[1] is not None and abs(x[1] - y[1]) > 0.5)]
    seen = sum(1 for x in ha if x[0])
    check(seen > len(ha) * 0.2, f'rays meet faces: {seen} of {len(ha)}')
    check(not diff, f'what a player sees is the same: {len(eyes)} points × {len(dirs)} directions, {len(diff)} differ ({time.time() - t0:.0f} s)')
    for i in diff[:5]:
        print('   ', [round(v) for v in eyes[i // len(dirs)]], dirs[i % len(dirs)], ha[i], '→', hb[i])
A.finish()
