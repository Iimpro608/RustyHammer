"""What a typical house costs in engine limits on the real map. On a sandbox copy of the owner's edit copy of
Widows Field the editor builds, step by step, a foundation, two rooms, doors with leaves and windows, two
gable roofs, a stair and 512 units of palisade; after each step the map is saved to its own file and
compiled with the real build's vbsp++ flags into the sandbox. The lumps are read from each BSP, so the
cost of every part kind is the difference to the step before.
usage: h_cost.py [--only-compile] [--nofound] [--noplinth] [--sink N]   (writes sbhouse/cost/cost<variant>.json)
--nofound: the house without the foundation (its step is the bare map), so the rooms take their own plinth;
--noplinth: and without that plinth, the walls straight in the ground; --sink N: walls N into the ground."""
import json, os, re, shutil, struct, subprocess, sys, time
from pathlib import Path

sys.path.insert(0, 'C:/Users/user/Desktop/gmod-server/tools/map-editor/wfedit-house/scripts/checks')
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
sys.path[:0] = [r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen', r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools']
from hlib import *
from bsp_lumps import lumps, LIMITS
import buildmodes as B

SRC = Path(r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/edit/rp_widowsfield_a1.vmf')
CD = Path(W) / 'cost'
CD.mkdir(exist_ok=True)
BASE = CD / 'wf_base.vmf'
STEPS = ['base', 'found', 'rooms', 'openings', 'roofs', 'stair', 'palisade']
NOFOUND = '--nofound' in sys.argv
NOPLINTH = '--noplinth' in sys.argv
SINK = float(sys.argv[sys.argv.index('--sink') + 1]) if '--sink' in sys.argv else None
VAR = ('_nf' if NOFOUND else '') + ('_np' if NOPLINTH else '') + (f'_s{SINK:g}' if SINK is not None else '')


def stem(step):
    return 'wf_base' if step == 'base' else f'wf{VAR}_{step}'


def compile_(vmf):
    for old in CD.glob(vmf.stem + '.*'):
        if old.suffix != '.vmf':
            old.unlink()
    args = low_threads(B.tool_args('vbsp', str(vmf.with_suffix('')), 'full'))
    t = time.time()
    r = subprocess.run(args, creationflags=BELOW_NORMAL, capture_output=True, text=True, errors='replace', cwd=str(CD))
    (CD / (vmf.stem + '.vbsp.txt')).write_text(r.stdout + r.stderr, encoding='utf-8')
    bsp = vmf.with_suffix('.bsp')
    print(f'  vbsp++ {vmf.name}: exit {r.returncode}, {time.time() - t:.0f} s')
    return lumps(bsp) if bsp.exists() else None


if '--only-compile' not in sys.argv:
    shutil.copyfile(SRC, BASE)
    text = BASE.read_text(encoding='utf-8', errors='replace')
    m = re.search(r'"classname" "info_player_start".*?"origin" "([-\d.]+) ([-\d.]+) ([-\d.]+)"', text, re.S) or \
        re.search(r'"origin" "([-\d.]+) ([-\d.]+) ([-\d.]+)"[^}]*"classname" "info_player_start"', text, re.S)
    sx, sy = (round(float(m.group(1)) / 16) * 16, round(float(m.group(2)) / 16) * 16) if m else (0, 0)
    work = CD / 'wf_work.vmf'
    shutil.copyfile(BASE, work)
    install_copy()
    ed = Ed('hcost', args=(str(work),))

    def save(step):
        t0 = os.path.getmtime(work)
        ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=30)
        for _ in range(240):
            if os.path.getmtime(work) > t0:
                break
            time.sleep(0.5)
        time.sleep(2)
        shutil.copyfile(work, CD / f'{stem(step)}.vmf')

    def walls():
        return [p for p in ed.house(op='info')['parts'] if p['kind'] == 'wall']

    try:
        ed.wait_loaded(timeout=900)
        time.sleep(2)
        # the house: a 640×384 foundation, two rooms 320×320 on it, palisade 512 in front
        site = None
        for dx, dy in [(384, 384), (-1024, 384), (384, -1024), (-1024, -1024), (1400, 0), (0, 1400), (2000, 2000)]:
            x0, y0 = sx + dx, sy + dy
            try:
                ed.house(op='slab', kind='found', a=[x0, y0], b=[x0 + 640, y0 + 384], h=16)
                if NOFOUND:
                    ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=8)
                    check(not [p for p in ed.house(op='info')['parts'] if p['kind'] == 'found'], 'foundation undone')
                    ed.house(op='settings', clear_level=True)
                site = (x0, y0)
                break
            except RuntimeError as e:
                print('  foundation at', (x0, y0), 'refused:', e)
        check(site is not None, f'foundation near the player start: {site}')
        x0, y0 = site
        save('found')
        if SINK is not None:
            ed.house(op='settings', sink=SINK)
        ed.house(op='settings', plinth=not NOPLINTH)
        ed.house(op='room', a=[x0 + 32, y0 + 32], b=[x0 + 352, y0 + 352])
        ed.house(op='room', a=[x0 + 352, y0 + 32], b=[x0 + 608, y0 + 352])
        check(len(walls()) == 7, f'two rooms sharing a wall: {len(walls())} walls')
        save('rooms')
        def at(a, b):
            return next(v for v in walls() if v['a'] == a and v['b'] == b)

        south = [(w['a'], w['b']) for w in walls() if w['a'][1] == w['b'][1] == y0 + 32]
        north = [(w['a'], w['b']) for w in walls() if w['a'][1] == w['b'][1] == y0 + 352]
        for a, b in south:
            ln = abs(b[0] - a[0])
            ed.house(op='opening', ent=at(a, b)['ent'], u=ln * 0.3, kind='door', leaf=True)
            ed.house(op='opening', ent=at(a, b)['ent'], u=ln * 0.72, kind='window')
        for a, b in north:
            ed.house(op='opening', ent=at(a, b)['ent'], u=abs(b[0] - a[0]) / 2, kind='window')
        check(sum(len(w['ops']) for w in walls()) == 6, f'2 doors, 4 windows: {sum(len(w["ops"]) for w in walls())}')
        save('openings')
        ed.house(op='roof', at=[x0 + 192, y0 + 192], kind='gable', by=40, w=16, floor=True)
        ed.house(op='roof', at=[x0 + 480, y0 + 192], kind='gable', by=40, w=16, floor=True)
        save('roofs')
        ed.house(op='stair', a=[x0 + 80, y0 + 300], b=[x0 + 300, y0 + 300], h=96, w=48)
        save('stair')
        ed.house(op='fence', a=[x0 + 64, y0 - 96], b=[x0 + 576, y0 - 96], kind='stake', h=64)
        save('palisade')
        parts = ed.house(op='info')['parts']
        json.dump(parts, open(CD / 'parts.json', 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
    finally:
        ed.stop()

res = {}
for s in STEPS:
    f = CD / f'{stem(s)}.vmf'
    if f.exists():
        res[s] = compile_(f)
json.dump(res, open(CD / f'cost{VAR}.json', 'w'), indent=1)
keys = ['brushes', 'brushsides', 'planes', 'faces', 'origfaces', 'vertexes', 'edges', 'surfedges', 'primitives', 'primverts', 'primindices', 'leaffaces', 'leafbrushes', 'nodes', 'leaves', 'texinfo']
print('step'.ljust(10) + ''.join(k[:11].rjust(12) for k in keys))
prev = None
for s in STEPS:
    L = res.get(s)
    if not L:
        continue
    print(s.ljust(10) + ''.join(str(L[k]).rjust(12) for k in keys))
    if prev:
        print(('  +').ljust(10) + ''.join(f'{L[k] - prev[k]:+d}'.rjust(12) for k in keys))
    prev = L
if prev:
    print('limit'.ljust(10) + ''.join(str(LIMITS.get(k, '')).rjust(12) for k in keys))
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
