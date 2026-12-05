"""«Онлайн», срез 1: a headless server and two editors on one map, real input in editor A.

Asserts in B's document and in the server's file, not in A's word: a lamp placed, moved, taken back and deleted
in A shows in B; what A holds B cannot take; A's undo is refused once B changed the thing after A; a save
writes the same text both editors have; killing and restarting a client, losing the network, killing and
restarting the server lose nothing accepted and never leave a half-written map; the server loads no graphics
library. Everything lives in scratchpad/sbcollab; the server listens on 127.0.0.1 only.

    python -I scripts/checks/collab_basic.py
"""
import glob, hashlib, json, os, re, shutil, socket, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ownport
from assetslib import box, WALL

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
sys.stderr.reconfigure(encoding='utf-8', errors='replace')

SB = os.environ.get('WF_SANDBOX') or 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
W = SB + '/sbcollab'
BUILT = os.environ.get('WF_COLLAB_EXE') or SB + '/collabtarget/debug/rusty-hammer.exe'
EXE = W + '/bin/wfcollab.exe'
SHOTS = W + '/shots'
MAP = W + '/maps/together/together.vmf'
CONTROL = range(42100, 42120)
SERVE = range(42120, 42140)
CODE = 'KQ7M3X'

FAILS = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)
    return c


def free(ports):
    for p in ports:
        s = socket.socket()
        try:
            s.bind(('127.0.0.1', p))
            return p
        except OSError:
            continue
        finally:
            s.close()
    raise RuntimeError(f'no free port in {ports}')


def until(what, fn, timeout=30, step=0.15):
    """fn() until it gives something true; that value, or None after timeout."""
    t0 = time.time()
    last = None
    while time.time() - t0 < timeout:
        try:
            last = fn()
        except (RuntimeError, OSError, KeyError, IndexError, TypeError):
            last = None
        if last:
            return last
        time.sleep(step)
    print(f'     (waited {timeout} s for {what})', flush=True)
    return None


def make_map():
    d = os.path.dirname(MAP)
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    t = 16
    solids = [box(-t, -t, -t, 512 + t, 512 + t, 0, WALL, 2), box(-t, -t, 0, 0, 512 + t, 256, WALL, 4), box(512, -t, 0, 512 + t, 512 + t, 256, WALL, 5),
              box(0, -t, 0, 512, 0, 256, WALL, 6), box(0, 512, 0, 512, 512 + t, 256, WALL, 7)]
    vmf = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
           'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(solids) + '}\n'
           'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "256 256 8"\n}\n'
           'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 240 220 400"\n\t"origin" "128 384 96"\n}\n'
           'entity\n{\n\t"id" "102"\n\t"classname" "light"\n\t"_light" "200 220 255 300"\n\t"origin" "384 384 96"\n}\n')
    open(MAP, 'w', newline='\r\n').write(vmf)
    json.dump({'format': 1, 'name': 'together', 'game_content': True, 'mounts': [], 'output': 'out'}, open(d + '/together.rhproj', 'w'), indent=1)


def env(who):
    e = dict(os.environ)
    base = f'{W}/{who}'
    e.update({
        'WF_EDIT_BASE': base + '/base', 'WF_AUTOSAVE_DIR': base + '/autosave', 'WF_EDIT_DIR': base + '/edit', 'WF_OUT_DIR': base + '/out',
        'WF_OWNER_EDITS': base + '/owner_edits.json', 'WF_SETTINGS': base + '/settings.json', 'WF_PREFS': base + '/prefs.json',
        'LOCALAPPDATA': base + '/lad', 'WF_DATA_DIR': base + '/data', 'WF_MAPS_DIR': W + '/maps', 'WF_BACKUP_DIR': base + '/backups',
        'PYTHONIOENCODING': 'utf-8',
    })
    os.makedirs(base, exist_ok=True)
    return e


# ------------------------------------------------------------------------------------------ server

class Server:
    def __init__(self, port=None):
        self.port = port or free(SERVE)
        self.err = f'{W}/server_{self.port}_{int(time.time() * 1000)}.err'
        self.proc = subprocess.Popen([EXE, '--serve', MAP, '--port', str(self.port), '--bind', '127.0.0.1', '--code', CODE, '--autosave', '5'],
                                     env=env('server'), stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=open(self.err, 'w', encoding='utf-8'),
                                     creationflags=0x4000)
        ok = until('the server to listen', lambda: f'слушаю 127.0.0.1:{self.port}' in self.text() or self.proc.poll() is not None, 60)
        if self.proc.poll() is not None or not ok:
            raise RuntimeError(f'server did not start: {self.text()}')
        print(f'[server] pid {self.proc.pid} port {self.port}', flush=True)

    def text(self):
        try:
            return open(self.err, encoding='utf-8', errors='replace').read()
        except OSError:
            return ''

    def stop(self):
        """The usual end: `stop` on its input saves and exits."""
        try:
            self.proc.stdin.write(b'stop\n')
            self.proc.stdin.flush()
        except OSError:
            pass
        try:
            return self.proc.wait(60)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            return None

    def kill(self):
        if self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait(30)


# ------------------------------------------------------------------------------------------ editor

class Ed:
    def __init__(self, who):
        self.who = who
        e = env(who)
        json.dump({'ui_scale': 1.0, 'tour_done': True}, open(e['WF_SETTINGS'], 'w', encoding='utf-8'))
        err = f'{W}/{who}_{int(time.time() * 1000)}.err'

        def spawn(port):
            return subprocess.Popen([EXE, '--control', str(port), '--hidden', '--start'], env=e, stdout=open(f'{W}/{who}.log', 'w'), stderr=open(err, 'w'),
                                    creationflags=0x4000)

        self.proc, self.port = ownport.launch(spawn, lambda: free(CONTROL), err)
        self.n = 0
        self.sock = socket.create_connection(('127.0.0.1', self.port), timeout=600)
        self.f = self.sock.makefile('rwb')
        print(f'[{who}] pid {self.proc.pid} port {self.port}', flush=True)

    def call(self, **cmd):
        self.n += 1
        cmd['id'] = self.n
        self.f.write((json.dumps(cmd, ensure_ascii=False) + '\n').encode())
        self.f.flush()
        line = self.f.readline()
        if not line:
            raise RuntimeError(f'connection closed on {cmd.get("cmd")} (exit {self.proc.poll()})')
        r = json.loads(line)
        if not r['ok']:
            raise RuntimeError(f"{cmd.get('cmd')} {cmd.get('op', '')}: {r['error']}")
        return r['result']

    def settle(self, frames=3):
        self.call(cmd='input', steps=[{'wait': frames}])
        while self.call(cmd='status')['input_pending']:
            time.sleep(0.02)

    def inp(self, *steps, frames=3):
        self.call(cmd='input', steps=list(steps))
        self.settle(frames)

    def key(self, k, frames=4):
        self.inp({'key': k}, frames=frames)

    def ctrl(self, k, frames=8):
        self.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=frames)

    def collab(self, op, **kw):
        return self.call(cmd='collab', op=op, **kw)

    def st(self):
        return self.collab('status')

    def lamps(self):
        return {e['id']: e for e in self.call(cmd='list', class_='light')['entities']} if False else \
            {e['id']: e for e in self.call(cmd='list', **{'class': 'light'})['entities']}

    def origin(self, i):
        e = self.lamps().get(i)
        return None if e is None else [round(v, 1) for v in e['origin']]

    def join(self, name):
        until(f'{self.who} up', lambda: self.call(cmd='app', op='state') is not None, 120)
        self.collab('join', addr=f'127.0.0.1:{SERVER.port}', code=CODE, name=name)
        s = until(f'{self.who} live on the map', lambda: (lambda s: s['phase'] == 'live' and s['map'] and s['cache'] and os.path.samefile(s['map'], s['cache']) and s)(self.st()), 120)
        until(f'{self.who} scene', lambda: self.call(cmd='status').get('loaded'), 120)
        return s

    def shot(self, name):
        p = f'{SHOTS}/{self.who}_{name}.png'
        self.call(cmd='window_shot', path=p)
        return p

    def kill(self):
        try:
            self.sock.close()
        except OSError:
            pass
        if self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait(60)


def same_lamps(a, b):
    la, lb = a.lamps(), b.lamps()
    return {k: [round(x, 1) for x in v['origin']] for k, v in la.items()} == {k: [round(x, 1) for x in v['origin']] for k, v in lb.items()}


def digests_equal(*eds):
    ds = [e.collab('digest')['digest'] for e in eds]
    return len(set(ds)) == 1 and ds[0]


def vmf_entities(path):
    """id → (classname, origin) of the file's entities; raises on a file that is not whole."""
    t = open(path, encoding='utf-8', errors='strict').read()
    if t.count('{') != t.count('}'):
        raise ValueError(f'unbalanced braces in {path}')
    out = {}
    for m in re.finditer(r'entity\r?\n\{\r?\n((?:\t"[^"]*" "[^"]*"\r?\n)+)', t):
        kv = dict(re.findall(r'\t"([^"]*)" "([^"]*)"', m.group(1)))
        out[int(kv['id'])] = (kv.get('classname'), kv.get('origin'))
    return out


def gpu_modules(pid):
    ps = f"(Get-Process -Id {pid}).Modules | ForEach-Object {{ $_.ModuleName }}"
    out = subprocess.run(['powershell', '-NoProfile', '-Command', ps], capture_output=True, text=True, timeout=60).stdout
    mods = [m.strip().lower() for m in out.splitlines() if m.strip()]
    bad = [m for m in mods if re.match(r'(d3d\d+|dxgi|vulkan-1|nvoglv|nvwgf|nvd3d|atiu|amdvlk|igd|opengl32|wgpu)', m)]
    return mods, bad


def handle_centre(ed, timeout=5):
    """The centre handle once it stays put: a selection from outside the view flies the camera to it, and the
    handle drawn before the flight ends is not where the press lands."""
    end = time.time() + timeout
    last = None
    while time.time() < end:
        c = (ed.call(cmd='ui').get('handles') or {}).get('centre')
        if c and last and max(abs(c[0] - last[0]), abs(c[1] - last[1])) < 0.5:
            return c
        last = c
        time.sleep(0.25)
    return last


def drag_handle(ed, dx, dy):
    """Pulls the selection's centre handle by real mouse input."""
    c = handle_centre(ed)
    ed.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [c[0] + dx, c[1] + dy], 'frames': 10}}, {'wait': 3}, {'release': 'left'}, frames=6)


# ------------------------------------------------------------------------------------------ the run

if os.path.exists(W):
    shutil.rmtree(W, ignore_errors=True)
os.makedirs(W + '/bin')
os.makedirs(SHOTS)
shutil.copy2(BUILT, EXE)
make_map()
# both editors' GPU slots at once: taken one by one, two such checks each hold one and wait for the other
ownport.reserve(2, 'collab_basic')
print('cpu free:', subprocess.run(['powershell', '-NoProfile', '-File', 'C:/Users/user/Desktop/RustyHammer/qa_cmp/tools/cpu_free.ps1'], capture_output=True, text=True).stdout.strip())

SERVER = Server()
A = B = None
try:
    # ---------------------------------------------------------------- the server alone: no graphics
    mods, bad = gpu_modules(SERVER.proc.pid)
    check(len(mods) > 5 and not bad, f'the server loads no graphics library ({len(mods)} modules, graphics: {bad})')

    # ---------------------------------------------------------------- two editors join
    A = Ed('a')
    B = Ed('b')
    sa = A.join('Аня')
    sb = B.join('Боря')
    check(sa['me']['name'] == 'Аня' and sb['me']['name'] == 'Боря', f'both in under their names: {sa["me"]}, {sb["me"]}')
    check(until('A sees Боря', lambda: [p for p in A.st()['peers'] if p['name'] == 'Боря'], 10) is not None, 'A sees Боря in the list')
    check(any(p['name'] == 'Аня' for p in B.st()['peers']), 'B sees Аня in the list')
    check(sa['me']['color'] != sb['me']['color'], 'each has a colour of their own')
    check(digests_equal(A, B), 'both start from the same map')
    mods2, bad2 = gpu_modules(SERVER.proc.pid)
    check(not bad2, f'the server still has no graphics library with two people on it ({bad2})')

    # B's camera sends where B looks
    B.call(cmd='camera', pos=[60, 60, 120], ang=[20, 45])
    check(until('A sees where B looks', lambda: [p for p in A.st()['peers'] if p['name'] == 'Боря' and p['look']], 10) is not None, 'A sees where B looks')

    # ---------------------------------------------------------------- place a lamp in A by hand
    A.call(cmd='camera', pos=[256, 40, 200], ang=[40, 90])
    A.settle(6)
    before = set(A.lamps())
    v = A.call(cmd='ui')['view_rect']
    mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2 + 40]
    A.key('L')
    A.inp({'move': mid}, {'wait': 3}, {'click': 'left'}, {'wait': 3}, frames=6)
    A.key('Escape')
    new = until('a new lamp in A', lambda: set(A.lamps()) - before, 10)
    check(bool(new), f'L and a click put a lamp down in A: {new}')
    lamp = min(new) if new else None
    A.shot('1_placed')
    check(lamp is not None and until('the lamp in B', lambda: B.origin(lamp) == A.origin(lamp) and B.origin(lamp), 10), f'B has the lamp {lamp} where A put it: {lamp and B.origin(lamp)}')
    sid = A.st()
    check(lamp is not None and lamp > 102, f'the new id is from A\'s range, above the map\'s: {lamp}, lease left {sid["lease"]}')

    # ---------------------------------------------------------------- A holds it: B cannot take it
    A.call(cmd='select', ids=[lamp])
    A.settle(4)
    held = until('B sees it held', lambda: lamp in B.st()['held_by_others'].get('Аня', []), 10)
    check(bool(held), 'B sees the lamp held by Аня')
    B.call(cmd='select', ids=[lamp])
    B.settle(4)
    until('B lets go of it', lambda: lamp not in [e['id'] for e in B.call(cmd='list', selected=True)['entities']], 5)
    sel_b = [e['id'] for e in B.call(cmd='list', selected=True)['entities']]
    check(lamp not in sel_b, f'B\'s selection drops what Аня holds: {sel_b}')
    check(any('занято' in n for n in B.st()['notes']), f'B is told «занято»: {B.st()["notes"][-2:]}')

    # ---------------------------------------------------------------- move by hand in A, then take it back
    o0 = A.origin(lamp)
    drag_handle(A, 120, 0)
    o1 = until('the lamp moved in A', lambda: A.origin(lamp) != o0 and A.origin(lamp), 5)
    check(bool(o1), f'dragging the handle moved it in A: {o0} -> {o1}')
    check(until('B sees the move', lambda: B.origin(lamp) == o1, 10) is not None, f'B sees it moved: {B.origin(lamp)}')
    A.shot('2_moved')
    B.shot('2_moved_seen')
    A.ctrl('Z')
    check(until('undo in A', lambda: A.origin(lamp) == o0, 5) is not None, f'Ctrl+Z in A puts it back: {A.origin(lamp)}')
    check(until('undo reaches B', lambda: B.origin(lamp) == o0, 10) is not None, f'B sees A\'s undo: {B.origin(lamp)}')

    # ---------------------------------------------------------------- A's undo over B's later change is refused
    # closer to 101: from the first spot its handle sits under the light bar at the view's top in 1280x800
    A.call(cmd='camera', pos=[128, 200, 220], ang=[40, 90])
    A.call(cmd='select', ids=[101])
    A.settle(6)
    o101 = A.origin(101)
    drag_handle(A, 0, -80)
    a101 = until('101 moved in A', lambda: A.origin(101) != o101 and A.origin(101), 5)
    check(bool(a101), f'A moved lamp 101: {o101} -> {a101}')
    A.call(cmd='camera', pos=[256, 40, 200], ang=[40, 90])
    until('B sees 101 moved', lambda: B.origin(101) == a101, 10)
    A.call(cmd='select', clear=True)
    A.settle(3)
    until('101 free', lambda: 101 not in sum(B.st()['held_by_others'].values(), []), 5)
    B.call(cmd='select', ids=[101])
    B.settle(3)
    B.call(cmd='move', ids=[101], delta=[0, 0, 32])
    b101 = until('B moved 101', lambda: B.origin(101) != a101 and B.origin(101), 5)
    check(until('A sees B\'s move', lambda: A.origin(101) == b101, 10) is not None, f'A sees B\'s move of 101: {A.origin(101)}')
    B.call(cmd='select', clear=True)
    B.settle(3)
    until('101 free for A', lambda: 101 not in sum(A.st()['held_by_others'].values(), []), 5)
    A.ctrl('Z')
    time.sleep(1.0)
    check(A.origin(101) == b101 and B.origin(101) == b101, f'A\'s undo does not throw away B\'s move: A {A.origin(101)} B {B.origin(101)} want {b101}')
    rep = json.dumps(A.call(cmd='ui'), ensure_ascii=False)
    check('уже изменил' in rep or any('уже изменил' in n for n in A.st()['notes']), 'A is told who changed it after them')
    A.shot('3_undo_refused')

    # ---------------------------------------------------------------- delete in A
    A.call(cmd='select', ids=[lamp])
    A.settle(3)
    A.key('Delete', frames=6)
    check(until('gone in A', lambda: lamp not in A.lamps(), 5) is not None, 'Delete removes the lamp in A')
    check(until('gone in B', lambda: lamp not in B.lamps(), 10) is not None, 'and in B')
    check(until('holds released', lambda: lamp not in B.st()['held_by_others'].get('Аня', []), 5) is not None,
          f'deleting lets go of the hold: B sees {B.st()["held_by_others"]}, A selects {[e["id"] for e in A.call(cmd="list", selected=True)["entities"]]}')

    # ---------------------------------------------------------------- save: the server's file is what both have
    A.ctrl('S')
    sv = until('the server saved', lambda: (lambda s: s['saved'] and s['saved']['ok'] and s['saved'])(A.st()), 20)
    check(bool(sv), f'Ctrl+S in A has the server save: {sv}')
    check(until('B same', lambda: same_lamps(A, B), 10) is not None and digests_equal(A, B), 'A and B hold the same map')
    text = open(MAP, 'rb').read()
    ra, rb = A.collab('digest'), B.collab('digest')
    sha = hashlib.sha256(text).hexdigest()
    check(ra['render_sha'] == rb['render_sha'], f'A and B write the same text ({ra["bytes"]} / {rb["bytes"]} bytes)')
    check(sha == ra['render_sha'], f'the server\'s file is byte for byte what A and B would write ({len(text)} vs {ra["bytes"]} bytes)')
    ents = vmf_entities(MAP)
    check(lamp not in ents and ents.get(101, (None, ''))[1] == ' '.join(f'{x:g}' for x in b101), f'the file has B\'s 101 and no deleted lamp: {ents.get(101)}')
    backups = glob.glob(f'{W}/server/backups/**/*.vmf', recursive=True)
    check(len(backups) >= 1, f'the old file went to backups first ({len(backups)})')

    # ---------------------------------------------------------------- a client dies mid-edit and comes back
    A.call(cmd='select', ids=[102])
    # from the camera of the lamp steps 102 sits up under the «Свет» bar of the mode a selected light opens
    A.call(cmd='camera', pos=[384, 60, 220], ang=[30, 90])
    A.settle(3)
    o102 = A.origin(102)
    drag_handle(A, -60, 0)
    done = A.origin(102)
    c = handle_centre(A)
    A.inp({'move': c}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [c[0], c[1] + 50], 'frames': 10}}, {'wait': 3}, frames=3)
    mid = A.origin(102)
    time.sleep(0.4)
    A.kill()
    check(done != o102, f'A moved 102 and let go: {o102} -> {done}')
    seen = until('B settles', lambda: B.origin(102) in (done, mid) and B.origin(102), 5)
    check(bool(seen), f'A died mid-drag: B has what A had let go of or the drag so far, nothing else: B {B.origin(102)}, let go {done}, mid {mid}')
    check(until('A gone from B\'s list', lambda: not [p for p in B.st()['peers'] if p['name'] == 'Аня'], 45) is not None, 'B sees Аня leave')
    check(until('hold released on loss', lambda: not B.st()['held_by_others'].get('Аня'), 5) is not None, 'Аня\'s hold goes with her')
    A = Ed('a')
    A.join('Аня')
    A.call(cmd='camera', pos=[256, 40, 200], ang=[40, 90])
    A.settle(6)
    check(digests_equal(A, B), 'A comes back to the same map as B')
    check(A.origin(102) == B.origin(102), f'and its last move: {A.origin(102)}')

    # ---------------------------------------------------------------- the network drops: work goes on and arrives
    A.collab('drop')
    until('A lost', lambda: A.st()['phase'] in ('lost', 'hello', 'connecting'), 5)
    A.call(cmd='select', ids=[102])
    A.settle(3)
    o = A.origin(102)
    drag_handle(A, 50, 0)
    moved = A.origin(102)
    check(moved != o, f'A works on while cut off: {o} -> {moved}')
    check(until('A back', lambda: A.st()['phase'] == 'live', 30) is not None, 'A gets back by itself')
    check(until('B gets the offline move', lambda: B.origin(102) == moved, 15) is not None, f'what A did while cut off reaches B: {B.origin(102)} want {moved}')
    check(until('nothing left unsent', lambda: A.st()['unconfirmed'] == 0, 10) is not None, 'and nothing is left unconfirmed')
    A.call(cmd='select', clear=True)
    A.settle(3)

    # ---------------------------------------------------------------- the server dies: the file is whole, the journal has the rest
    port = SERVER.port
    B.call(cmd='select', ids=[102])
    B.settle(3)
    B.call(cmd='move', ids=[102], delta=[0, 40, 0])
    after = until('B moved 102', lambda: B.origin(102), 5)
    until('A sees it', lambda: A.origin(102) == after, 10)
    until('accepted', lambda: B.st()['unconfirmed'] == 0, 10)
    B.call(cmd='select', clear=True)
    B.settle(2)
    SERVER.kill()
    side = MAP[:-4] + '.together'
    ents = vmf_entities(MAP)
    check(True, f'after the kill the map on disk is whole ({len(ents)} entities)')
    st = json.load(open(side + '/state.json', encoding='utf-8'))
    check('saved' in st, f'state.json is whole: saved seq {st.get("saved", {}).get("seq")}')
    check(not glob.glob(os.path.dirname(MAP) + '/*.tmp*'), 'no temporary file left beside the map')
    SERVER = Server(port)
    check(until('A back after restart', lambda: A.st()['phase'] == 'live', 40) is not None, 'A reconnects to the restarted server')
    check(until('B back after restart', lambda: B.st()['phase'] == 'live', 40) is not None, 'B reconnects too')
    check(until('same after restart', lambda: digests_equal(A, B), 20) is not None, 'both have the same map after the restart')
    check(B.origin(102) == after and A.origin(102) == after, f'B\'s last move survived the server\'s death (journal): {A.origin(102)} want {after}')

    # ---------------------------------------------------------------- the server stops: saved, and the file opens the same
    code = SERVER.stop()
    check(code == 0, f'`stop` saves and ends the server (exit {code})')
    ents = vmf_entities(MAP)
    check(ents.get(102, (None, ''))[1] == ' '.join(f'{x:g}' for x in after), f'the saved file has the last move: {ents.get(102)}')
    want = A.collab('digest')['digest']
    B.collab('leave')
    B.call(cmd='open', path=MAP, force=True)
    until('B opened the file', lambda: B.call(cmd='status').get('loaded') and os.path.samefile(B.call(cmd='status')['file'], MAP), 120)
    check(B.collab('digest')['digest'] == want, 'the saved file opens to exactly the map A has')
    B.shot('4_reopened')
finally:
    for e in (A, B):
        if e:
            e.kill()
    if SERVER:
        SERVER.kill()

if FAILS:
    print(f'{len(FAILS)} FAILED:', *FAILS, sep='\n  ')
    print('sandbox kept:', W)
    sys.exit(1)
# the frames outlive the sandbox, to be looked at
shutil.rmtree(SB + '/collab_shots', ignore_errors=True)
shutil.copytree(SHOTS, SB + '/collab_shots')
shutil.rmtree(W, ignore_errors=True)
print('all ok; frames in', SB + '/collab_shots')
