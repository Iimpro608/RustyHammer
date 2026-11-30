"""Full builds that keep what did not change, driven by real input (F9 → «Полная» → «Собрать») at one display scale.

In a fresh sandbox: a first full build; then one entity key changed (not a light, not a model) and a second full build:
  - vbsp only rewrites the entities, vvis and vrad do not run, the pak comes from the last build and most lumps'
    LZMA from the cache;
  - the build window lists what was kept («свет не пересчитан…», the pak, the lumps);
  - the second build's map is byte for byte what today's pack.py makes of the same compiled BSP.
Compilers get 6 threads at below normal priority (the sandbox stand-in of edits.py). Nothing is installed.

usage: python opt_build.py [scale]   env OPT_PY: folders with the scripts under test (default sandbox pybuild;pyfix)"""
import hashlib, json, os, re, shutil, struct, subprocess, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import optlib as L
from optlib import check, done

GEN_VMF = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/rp_widowsfield_a1.vmf'
GEN = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen'
TOOLS = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools'
SB = L.W
EDITS_PY = os.environ.get('OPT_EDITS_PY', SB + '/edits_wrap.py')
PY = os.environ.get('OPT_PY', SB + '/pybuild;' + SB + '/pyfix')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'bld{int(scale * 10)}'
W = f'{SB}/{tag}'
if os.path.exists(W):
    shutil.rmtree(W, onexc=lambda f, p, e: (os.chmod(p, 0o666), f(p)))
for d in ('base', 'edit', 'out', 'bin', 'shots', 'lad', 'autosave'):
    os.makedirs(f'{W}/{d}')
shutil.copyfile(GEN_VMF, W + '/base/rp_widowsfield_a1.gen.vmf')
L.W, L.SHOTS, L.EXE = W, W + '/shots', W + '/bin/wfopt.exe'
shutil.copy2(L.BUILT, L.EXE)
r = subprocess.run([sys.executable, TOOLS + '/edits.py', 'open', '--no-launch'], capture_output=True, text=True, encoding='utf-8', env=L.env())
EDIT = W + '/edit/rp_widowsfield_a1.vmf'
check(r.returncode == 0 and os.path.exists(EDIT), 'working copy made by edits.py open')

e = L.Ed(tag, scale, extra_env={'WF_EDITS_PY': EDITS_PY, 'OPT_PY': PY, 'OPT_THREADS': '6', 'PYTHONPATH': TOOLS + os.pathsep + GEN})


def bs():
    return e.call(cmd='compile', op='status')


def start(mode):
    e.key('F9', frames=8)
    for _ in range(90):
        if (bs().get('plan') or {}).get(mode):
            break
        time.sleep(1)
    e.click(f'build:mode:{mode}')
    e.settle(4)
    inst = (bs() or {}).get('install')
    for _ in range(2):
        e.click('build:go', frames=8)
        t0 = time.time()
        while time.time() - t0 < 20:
            j = bs().get('job') or {}
            if j.get('mode') == mode and j.get('running'):
                return True, inst
            time.sleep(0.5)
    return False, inst


def wait_job(limit=1800):
    t0 = time.time()
    while time.time() - t0 < limit:
        j = bs().get('job') or {}
        if j and not j.get('running'):
            return j
        time.sleep(2)
    return bs().get('job') or {}


def sha1(p):
    return hashlib.sha1(open(p, 'rb').read()).hexdigest()


try:
    e.wait_loaded()
    e.key('Escape', frames=6)

    ok, inst = start('full')
    check(ok and inst is False, f'first full build started, «в игру» off ({inst})')
    j1 = wait_job()
    st1 = j1.get('state') or j1
    check(st1.get('exit') == 0 and not st1.get('error'), f"first build done: exit {st1.get('exit')}, {st1.get('done')}")
    check(not st1.get('reused'), f"nothing to keep on the first build: {st1.get('reused')}")
    e.key('Escape', frames=4)

    text = open(EDIT, encoding='utf-8').read()
    m = re.search(r'entity\n\{\n\t"id" "(\d+)"\n\t"classname" "info_player_start"', text)
    eid = int(m.group(1))
    e.call(cmd='set', ids=[eid], kv={'targetname': 'opt_probe'})
    e.settle(6)

    ok, _ = start('full')
    check(ok, 'second full build started')
    e.settle(30)
    j2 = wait_job()
    st2 = j2.get('state') or j2
    kept = st2.get('reused') or []
    print('  kept:', *kept, sep='\n    ')
    check(st2.get('exit') == 0 and not st2.get('error'), f"second build done: {st2.get('done')}")
    check(set(st2.get('stages') or []) == {'vbsp', 'pack'}, f"only vbsp -onlyents and the pack ran: {st2.get('stages')}")
    check(any(k.startswith('свет не пересчитан') for k in kept) and any(k.startswith('видимость не пересчитана') for k in kept),
          'the window says light and visibility were kept')
    pak = st2.get('pak') or {}
    # vbsp -onlyents rewrites the raw pak lump (cubemap patches), so bspzip must run again; the pak is kept only when it is the same
    def raw_pak(p):
        b = open(p, 'rb').read()
        o, n = struct.unpack_from('<ii', b, 8 + 16 * 40)
        return b[o:o + n]
    same_raw = raw_pak(W + '/out/rp_wf_edit.prev.bsp') == raw_pak(W + '/out/rp_wf_edit.bsp')
    check((pak.get('cache') == 'hit') == same_raw and any('упаковывались' in k for k in kept) == same_raw, f"pak kept only if the raw pak is the same: {pak.get('cache')}, raw same {same_raw}")
    lumps = pak.get('lumps') or [0, 0]
    check(lumps[0] > 0 and lumps[0] > lumps[1] and any(k.startswith('сжатие') for k in kept), f'lumps taken compressed / compressed now: {lumps}')
    e.settle(4)
    L.check(True, 'shot ' + e.shot('kept'))

    raw, fin = W + '/out/rp_wf_edit.bsp', W + '/out/final/rp_wf_edit.bsp'
    r = subprocess.run([sys.executable, SB + '/packcmp.py', 'orig', tag + '_today', '--raw', raw], capture_output=True, text=True, encoding='utf-8')
    today = json.loads(r.stdout.strip().splitlines()[-1]) if r.returncode == 0 else {}
    check(today.get('sha1') == sha1(fin), f"the map is what today's pack.py makes of the same compiled BSP: {today.get('sha1', r.stderr[-200:])[:12]} / {sha1(fin)[:12]}")
    check(not os.path.exists('C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod/maps/rp_wf_edit.bsp')
          or os.path.getmtime('C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod/maps/rp_wf_edit.bsp') < os.path.getmtime(W + '/base/rp_widowsfield_a1.gen.vmf'),
          'nothing installed into the game')
finally:
    e.stop()
done()
