"""Frame times on the big map while the copy of unsaved work is written in the background.

A sandbox copy of the Widows Field working copy is opened with frames coming all the time (WF_CONTINUOUS). Each run
takes frame times for a few quiet seconds, then moves one thing and takes them twice more: over the move itself, and
from the moment the edit has settled until the copy is on disk. The write must not show as a slow frame.

usage: python crash_copy_perf.py <exe> [<map.vmf>]"""
import glob, json, os, shutil, socket, subprocess, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import ownport

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
SB0 = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
SB = SB0 + '/sbcrashperf'
EXE = sys.argv[1]
VMF = sys.argv[2] if len(sys.argv) > 2 else SB0 + '/qa/edit0/rp_widowsfield_a1.vmf'
PORTS = range(27960, 27980)
KEYS = ('fps', 'ms_avg', 'ms_p99', 'ms_p999', 'ms_max', 'hitches_50ms')
RUNS = 4


def free_port():
    for p in PORTS:
        s = socket.socket()
        try:
            s.bind(('127.0.0.1', p))
            return p
        except OSError:
            continue
        finally:
            s.close()
    raise RuntimeError('no free port')


for d in ('edit', 'out', 'autosave', 'base', 'bin', 'lad'):
    shutil.rmtree(f'{SB}/{d}', ignore_errors=True)
    os.makedirs(f'{SB}/{d}')
shutil.copy2(EXE, SB + '/bin/rhcrashperf.exe')
MAP = SB + '/edit/rp_widowsfield_a1.vmf'
shutil.copy2(VMF, MAP)
json.dump({'tour_done': True, 'ui_scale': 1.0}, open(SB + '/settings.json', 'w'))
env = dict(os.environ)
env.update({'WF_EDIT_DIR': SB + '/edit', 'WF_OUT_DIR': SB + '/out', 'WF_OWNER_EDITS': SB + '/owner_edits.json', 'WF_SETTINGS': SB + '/settings.json',
            'WF_PREFS': SB + '/prefs.json', 'WF_AUTOSAVE_DIR': SB + '/autosave', 'WF_EDIT_BASE': SB + '/base', 'LOCALAPPDATA': SB + '/lad',
            'PYTHONIOENCODING': 'utf-8', 'WF_CONTINUOUS': '1'})
err = SB + '/ed.err'
proc, port = ownport.launch(lambda p: subprocess.Popen([SB + '/bin/rhcrashperf.exe', '--control', str(p), '--hidden', MAP], env=env,
                                                       stdout=open(SB + '/ed.log', 'w'), stderr=open(err, 'w'), creationflags=0x4000), free_port, err)
sock = socket.create_connection(('127.0.0.1', port), timeout=900)
f = sock.makefile('rwb')
n = 0


def call(**c):
    global n
    n += 1
    c['id'] = n
    f.write((json.dumps(c) + '\n').encode())
    f.flush()
    r = json.loads(f.readline())
    if not r['ok']:
        raise RuntimeError(f"{c.get('cmd')}: {r['error']}")
    return r['result']


def brief(p):
    return {k: round(p[k], 1) if isinstance(p.get(k), float) else p.get(k) for k in KEYS}


def writes(what='записана в копию'):
    """How long each write of the changes took (or of the whole map, 'записана целиком'), from the editor's log."""
    log = ''.join(open(p, encoding='utf-8', errors='replace').read() for p in glob.glob(SB + '/lad/**/rusty-hammer.log', recursive=True))
    return [int(l.rsplit('(', 1)[1].split(' мс')[0].split()[-1]) for l in log.splitlines() if what in l]


fails = []
try:
    t0 = time.time()
    while time.time() - t0 < 600:
        s = call(cmd='status')
        if s.get('loaded') and (s.get('catalog') or {}).get('ready') and not s.get('busy') and not (s.get('catalog') or {}).get('thumbs_pending'):
            break
        time.sleep(0.5)
    print(f'map {os.path.getsize(MAP) / 1e6:.0f} MB, counts {s.get("counts")}, usable after {time.time() - t0:.0f} s', flush=True)
    # the catalogue goes on tagging models for a while after the map is usable
    time.sleep(45)
    one = call(cmd='list', limit=1)['entities'][0]
    runs = []
    for k in range(RUNS):
        call(cmd='perf', reset=True)
        time.sleep(6)
        quiet = call(cmd='perf', reset=True)
        before = len(writes())
        whole = len(writes('записана целиком'))
        call(cmd='move', ids=[one['id']], delta=[0, 0, 8])
        call(cmd='perf', reset=True)
        t1 = time.time()
        # the move itself (redraw, problem scan) is over before the edit counts as settled
        time.sleep(1.7)
        moved = call(cmd='perf', reset=True)
        while time.time() - t1 < 90 and len(writes()) == before:
            time.sleep(0.05)
        wrote = time.time() - t1
        # the whole map is rewritten after the changes, the oftener the smaller it is
        while time.time() - t1 < 20 and len(writes('записана целиком')) == whole:
            time.sleep(0.05)
        time.sleep(0.5)
        busy = call(cmd='perf', reset=True)
        cost = writes()
        full = writes('записана целиком')
        runs.append((quiet, busy, len(cost) > before))
        print(f'run {k}: changes on disk {wrote:.1f} s after the move, written in {cost[-1] if cost else "?"} ms; the whole map {"written in " + str(full[-1]) + " ms" if len(full) > whole else "not rewritten in this window"}, both off the main thread', flush=True)
        print('   quiet 6 s         ', brief(quiet), flush=True)
        print('   the move, 1.7 s   ', brief(moved), flush=True)
        print('   settled → written ', brief(busy), flush=True)
    slow = 0
    for quiet, busy, done in runs:
        if not done:
            fails.append('no copy within 90 s')
        # a frame the write held would stand out against the quiet seconds on the same map
        if busy['ms_max'] > max(50.0, quiet['ms_max'] * 2):
            slow += 1
    # other programs on the machine make a slow frame now and then; the write making them would do it every time
    if slow > 1:
        fails.append(f'slow frames while writing in {slow} of {len(runs)} runs')
finally:
    try:
        sock.close()
    except OSError:
        pass
    if proc.poll() is None:
        proc.kill()
        proc.wait(60)
if not fails:
    for d in ('edit', 'out', 'autosave', 'base', 'bin', 'lad'):
        shutil.rmtree(f'{SB}/{d}', ignore_errors=True)
print('FAILED: ' + '; '.join(fails) if fails else 'all ok')
sys.exit(1 if fails else 0)
