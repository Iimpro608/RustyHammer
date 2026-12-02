"""Sandbox editor runs for the build-tool checks (h*.py): a renamed copy on a free port from 27880, every path
under the sandbox, stopped by its own PID.

WF_HOUSE_SB  sandbox root; the editor's files go to <root>/sbhouse
WF_HOUSE_EXE the editor to test (default <root>/housetarget/release/rusty-hammer.exe)"""
import json, os, shutil, socket, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
SB = os.environ.get('WF_HOUSE_SB', 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad').replace('\\', '/')
W = SB + '/sbhouse'
SHOTS = W + '/shots'
os.makedirs(SHOTS, exist_ok=True)
os.makedirs(W + '/maps', exist_ok=True)


# the owner's PC must stay usable: checks and everything they start run below normal, compilers on 6 threads
BELOW_NORMAL = 0x4000
try:
    import ctypes
    ctypes.windll.kernel32.SetPriorityClass(ctypes.windll.kernel32.GetCurrentProcess(), BELOW_NORMAL)
except Exception:
    pass


def low_threads(args, n=6):
    args = list(args)
    if '-threads' in args:
        args[args.index('-threads') + 1] = str(n)
    else:
        args[1:1] = ['-threads', str(n)]
    return args


def free_port():
    # another sandbox may sit on a fixed port; a checker must never talk to an editor it did not start
    for port in range(27880, 27980):
        t = socket.socket()
        try:
            t.bind(('127.0.0.1', port))
            return port
        except OSError:
            continue
        finally:
            t.close()
    raise RuntimeError('no free control port')
BUILT = os.environ.get('WF_HOUSE_EXE', SB + '/housetarget/release/rusty-hammer.exe')
EXE = W + '/bin/rhhouse.exe'
TESTMAP = W + '/maps/house_test.vmf'
if not os.path.exists(TESTMAP):
    subprocess.run([sys.executable, HERE + '/house_testmap.py', TESTMAP], check=True, stdout=subprocess.DEVNULL)


def env(extra=None):
    e = dict(os.environ)
    e.update({
        'WF_EDIT_BASE': W + '/base', 'WF_AUTOSAVE_DIR': W + '/autosave', 'WF_EDIT_DIR': W + '/edit', 'WF_OUT_DIR': W + '/out',
        'WF_OWNER_EDITS': W + '/owner_edits.json', 'WF_SETTINGS': W + '/settings.json', 'WF_PREFS': W + '/prefs.json',
        'LOCALAPPDATA': W + '/lad', 'PYTHONIOENCODING': 'utf-8',
    })
    if extra:
        e.update(extra)
    return e


def install_copy(src=BUILT):
    os.makedirs(W + '/bin', exist_ok=True)
    # Windows holds the image of the editor that just exited for a moment
    for i in range(20):
        try:
            shutil.copy2(src, EXE)
            return
        except PermissionError:
            if i == 19:
                raise
            time.sleep(1)


class Ed:
    def __init__(self, tag, extra_env=None, args=()):
        self.tag = tag
        # a leftover autosave of the same map would bring up the restore offer over the window
        shutil.rmtree(W + '/autosave', ignore_errors=True)
        self.errlog = f'{W}/{tag}.err'
        import ownport

        def spawn(port):
            log = open(f'{W}/{tag}.log', 'w'), open(self.errlog, 'w')
            return subprocess.Popen([EXE, '--control', str(port), '--hidden', *args], env=env(extra_env), stdout=log[0], stderr=log[1], creationflags=BELOW_NORMAL)

        # a GPU slot first, then connect only once our own editor says it holds the port
        self.proc, self.port = ownport.launch(spawn, free_port, self.errlog)
        self.n = 0
        t0 = time.time()
        while True:
            try:
                self.sock = socket.create_connection(('127.0.0.1', self.port), timeout=600)
                break
            except OSError:
                if self.proc.poll() is not None:
                    raise RuntimeError(f'editor exited {self.proc.returncode}')
                if time.time() - t0 > 120:
                    raise RuntimeError('no control port')
                time.sleep(0.3)
        self.f = self.sock.makefile('rwb')

    def call(self, **cmd):
        self.n += 1
        cmd['id'] = self.n
        self.f.write((json.dumps(cmd) + '\n').encode())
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

    def wait_loaded(self, timeout=300):
        t0 = time.time()
        while time.time() - t0 < timeout:
            ok, s = self.try_call(cmd='status')
            if ok and s.get('loaded', s.get('ready')):
                return s
            time.sleep(0.5)
        raise RuntimeError('not loaded')

    def settle(self, frames=3):
        self.call(cmd='input', steps=[{'wait': frames}])
        while self.call(cmd='status')['input_pending']:
            time.sleep(0.02)

    def inp(self, *steps, frames=3):
        self.call(cmd='input', steps=list(steps))
        self.settle(frames)

    def ui(self):
        return self.call(cmd='ui')

    def rect(self, name):
        return ((self.ui() or {}).get('rects') or {}).get(name)

    def click_at(self, x, y, frames=4):
        self.inp({'move': [x, y]}, {'wait': 2}, {'click': 'left'}, frames=frames)

    def click(self, name, frames=4):
        r = self.rect(name)
        for _ in range(20):
            if r is not None:
                break
            self.settle(4)
            r = self.rect(name)
        if r is None:
            self.shot('norect')
            print('   ui keys:', sorted(((self.ui() or {}).get('rects') or {}).keys())[:40])
            raise RuntimeError(f'no rect {name}')
        # a row of the «Строить» card may lie below the fold of its scroll area: marks are not clipped
        # so may the kind tiles at its top, scrolled away above it once a long card was scrolled down
        card_tile = name.startswith('seg:') and any(k.startswith('build:kind:') and v == r for k, v in ((self.ui() or {}).get('rects') or {}).items())
        if (name.startswith(('build:', 'prop:')) or card_tile) and name != 'build:view':
            # without a mark for the card's scroll area: the side panel above the status bar
            view = lambda: self.rect('build:view') or [r[0], 90.0, r[2], 860.0]
            inside = lambda q, v: v[1] - 1 <= q[1] and q[3] <= v[3] + 1
            for _ in range(30):
                v = view()
                if inside(r, v):
                    break
                self.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 2}, {'wheel': -2 if r[3] > v[3] else 2}, frames=4)
                r = self.rect(name) or r
            # with the cursor now over the panel the card may change length (hover-only rows): read it again
            self.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 2}, frames=4)
            r = self.rect(name) or r
            if not inside(r, view()):
                self.shot('offpanel')
                raise RuntimeError(f'{name} stays off the panel: {r}')
        self.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)

    def key(self, k, frames=4):
        self.inp({'key': k}, frames=frames)

    def shot(self, name):
        p = f'{SHOTS}/{self.tag}_{name}.png'
        self.call(cmd='window_shot', path=p)
        return p

    def house(self, **kw):
        return self.call(cmd='house', **kw)

    def stop(self):
        try:
            self.sock.close()
        except OSError:
            pass
        if self.proc.poll() is None:
            self.proc.kill()
            # a killed editor at low priority on a busy machine can take a while to go
            self.proc.wait(90)


FAILS = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)
