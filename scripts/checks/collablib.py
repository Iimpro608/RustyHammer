"""Shared editing checks: a headless server on 127.0.0.1 and editors started through ownport.py, each with its own
data folders in one sandbox under the scratchpad. `init(name)` makes the sandbox; `finish()` deletes it when
everything passed and keeps the frames beside it."""
import json, os, re, shutil, socket, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ownport  # noqa: E402
from assetslib import box, WALL  # noqa: E402,F401

sys.stdout.reconfigure(encoding='utf-8', errors='replace')
sys.stderr.reconfigure(encoding='utf-8', errors='replace')

SB = os.environ.get('WF_SANDBOX') or 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
BUILT = os.environ.get('WF_COLLAB_EXE') or SB + '/collabtarget/debug/rusty-hammer.exe'
CONTROL = range(42100, 42120)
SERVE = range(42120, 42140)
CODE = 'KQ7M3XPA'

W = EXE = SHOTS = MAP = None
FAILS = []


def init(name, mapname='together', editors=2):
    """editors: the most this check runs side by side; their GPU slots are taken together before the first."""
    global W, EXE, SHOTS, MAP
    if editors:
        ownport.reserve(editors, f'collab {name}')
    W = f'{SB}/{name}'
    EXE = W + '/bin/wfcollab.exe'
    SHOTS = W + '/shots'
    MAP = f'{W}/maps/{mapname}/{mapname}.vmf'
    if os.path.exists(W):
        shutil.rmtree(W, ignore_errors=True)
    os.makedirs(W + '/bin')
    os.makedirs(SHOTS)
    os.makedirs(os.path.dirname(MAP))
    shutil.copy2(BUILT, EXE)
    print('cpu free:', cpu_free(), flush=True)


def cpu_free():
    return subprocess.run(['powershell', '-NoProfile', '-File', 'C:/Users/user/Desktop/RustyHammer/qa_cmp/tools/cpu_free.ps1'], capture_output=True, text=True).stdout.strip()


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)
    return c


def finish(name):
    if FAILS:
        print(f'{len(FAILS)} FAILED:', *FAILS, sep='\n  ')
        print('sandbox kept:', W)
        sys.exit(1)
    keep = f'{SB}/{name}_shots'
    shutil.rmtree(keep, ignore_errors=True)
    shutil.copytree(SHOTS, keep)
    shutil.rmtree(W, ignore_errors=True)
    print('all ok; frames in', keep)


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
    while time.time() - t0 < timeout:
        try:
            v = fn()
        except (RuntimeError, OSError, KeyError, IndexError, TypeError):
            v = None
        if v:
            return v
        time.sleep(step)
    print(f'     (waited {timeout} s for {what})', flush=True)
    return None


def write_map(world_solids, entities):
    vmf = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
           'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(world_solids) + '}\n' + entities)
    open(MAP, 'w', newline='\r\n').write(vmf)
    name = os.path.splitext(os.path.basename(MAP))[0]
    json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'}, open(os.path.dirname(MAP) + f'/{name}.rhproj', 'w'), indent=1)


def env(who):
    e = dict(os.environ)
    base = f'{W}/{who}'
    e.update({
        'WF_EDIT_BASE': base + '/base', 'WF_AUTOSAVE_DIR': base + '/autosave', 'WF_EDIT_DIR': base + '/edit', 'WF_OUT_DIR': base + '/out',
        'WF_OWNER_EDITS': base + '/owner_edits.json', 'WF_SETTINGS': base + '/settings.json', 'WF_PREFS': base + '/prefs.json',
        'LOCALAPPDATA': base + '/lad', 'WF_DATA_DIR': base + '/data', 'WF_MAPS_DIR': W + '/maps', 'WF_BACKUP_DIR': base + '/backups',
        'WF_CLIPBOARD_TEXT_FILE': W + '/clipboard.txt', 'WF_CLIPBOARD_FILE': W + '/no_picture.png',
        'PYTHONIOENCODING': 'utf-8',
        # a room started from an editor listens on this machine only, on a port of the checks' own
        'WF_COLLAB_BIND': '127.0.0.1', 'WF_COLLAB_PORT': str(SERVE.start + 10),
    })
    os.makedirs(base, exist_ok=True)
    return e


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


class Ed:
    def __init__(self, who, scale=1.0):
        self.who = who
        e = env(who)
        e['WF_SCALE'] = str(scale)
        # the scale comes from WF_SCALE alone: ui_scale on top of it multiplies (1.25 twice is 156 %)
        json.dump({'ui_scale': 1.0, 'tour_done': True, 'simple': os.environ.get('RH_LAYOUT', '').lower() != 'full'}, open(e['WF_SETTINGS'], 'w', encoding='utf-8'))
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

    def try_call(self, **cmd):
        try:
            return True, self.call(**cmd)
        except RuntimeError as e:
            return False, str(e)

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

    def rect(self, name):
        return ((self.call(cmd='ui') or {}).get('rects') or {}).get(name)

    def click(self, name, frames=6):
        r = until(f'rect {name}', lambda: self.rect(name), 20)
        if not r:
            raise RuntimeError(f'no rect {name}')
        self.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=frames)

    def collab(self, op, **kw):
        return self.call(cmd='collab', op=op, **kw)

    def st(self):
        return self.collab('status')

    def digest(self):
        return self.collab('digest')['digest']

    def join(self, name, port):
        until(f'{self.who} up', lambda: self.call(cmd='app', op='state') is not None, 120)
        self.collab('join', addr=f'127.0.0.1:{port}', code=CODE, name=name)
        s = until(f'{self.who} live on the map', lambda: (lambda s: s['phase'] == 'live' and s['map'] and s['cache'] and os.path.samefile(s['map'], s['cache']) and s)(self.st()), 120)
        until(f'{self.who} scene', lambda: self.call(cmd='status').get('loaded'), 120)
        return s

    def accepted(self):
        return self.st()['accepted']

    def quiet(self, timeout=10):
        """Nothing of this editor left to send or to be answered."""
        return until(f'{self.who} quiet', lambda: (lambda s: s['unconfirmed'] == 0 and s['unsent_things'] == 0)(self.st()), timeout)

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


def same(*eds, timeout=10):
    """All editors hold the same map (by fingerprint) once nothing is in flight."""
    def eq():
        for e in eds:
            if not e.quiet(2):
                return None
        ds = {e.digest() for e in eds}
        return len(ds) == 1
    return until('same map everywhere', eq, timeout)


def vmf_solid_ids(path):
    """Every id written inside a solid block of the file, with the solid it is in."""
    t = open(path, encoding='utf-8').read()
    out = []
    for m in re.finditer(r'\n(\t*)solid\r?\n\1\{\r?\n(.*?)\r?\n\1\}', t, re.S):
        ids = [int(x) for x in re.findall(r'"id" "(\d+)"', m.group(2))]
        out.append(ids)
    return out


def vmf_names(path):
    t = open(path, encoding='utf-8').read()
    return [n.lower() for n in re.findall(r'"targetname" "([^"]*)"', t)]


def gpu_modules(pid):
    ps = f"(Get-Process -Id {pid}).Modules | ForEach-Object {{ $_.ModuleName }}"
    out = subprocess.run(['powershell', '-NoProfile', '-Command', ps], capture_output=True, text=True, timeout=60).stdout
    mods = [m.strip().lower() for m in out.splitlines() if m.strip()]
    bad = [m for m in mods if re.match(r'(d3d\d+|dxgi|vulkan-1|nvoglv|nvwgf|nvd3d|atiu|amdvlk|igd|opengl32|wgpu)', m)]
    return mods, bad
