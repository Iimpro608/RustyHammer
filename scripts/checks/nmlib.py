"""Sandbox runs for the «Новая карта» checks: a renamed exe copy on a free port of 27940–27959, every data path
under scratchpad/sbnew, driven through the control port and real input events, stopped by its own PID."""
import glob, json, os, shutil, socket, subprocess, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
W = SB + '/sbnew'
SHOTS = W + '/shots'
MAPS = W + '/maps'
BUILT = SB + '/newtarget/release/rusty-hammer.exe'
EXE = W + '/bin/wfnew.exe'
# each agent keeps to its own range: WF_CHECK_PORTS=27980-27999
_lo, _hi = (int(x) for x in os.environ.get('WF_CHECK_PORTS', '27940-27959').split('-'))
PORTS = range(_lo, _hi + 1)


def env(extra=None):
    e = dict(os.environ)
    e.update({
        'WF_EDIT_BASE': W + '/base', 'WF_AUTOSAVE_DIR': W + '/autosave', 'WF_EDIT_DIR': W + '/edit', 'WF_OUT_DIR': W + '/out',
        'WF_OWNER_EDITS': W + '/owner_edits.json', 'WF_SETTINGS': W + '/settings.json', 'WF_PREFS': W + '/prefs.json',
        'LOCALAPPDATA': W + '/lad', 'WF_MAPS_DIR': MAPS, 'PYTHONIOENCODING': 'utf-8',
    })
    if extra:
        e.update(extra)
    return e


def install_copy(src=BUILT):
    os.makedirs(W + '/bin', exist_ok=True)
    os.makedirs(SHOTS, exist_ok=True)
    shutil.copy2(src, EXE)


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
    raise RuntimeError(f'no free port in {PORTS.start}-{PORTS.stop - 1}')


def log_text():
    out = ''
    for f in glob.glob(W + '/lad/**/rusty-hammer.log', recursive=True):
        out += open(f, encoding='utf-8', errors='replace').read()
    return out


class Ed:
    def __init__(self, tag, extra_env=None, args=('--start',), scale=None, size=None):
        self.tag = tag
        self.port = free_port()
        if scale is not None:
            s = {}
            p = W + '/settings.json'
            if os.path.exists(p):
                s = json.load(open(p, encoding='utf-8'))
            s['ui_scale'] = scale
            json.dump(s, open(p, 'w', encoding='utf-8'))
        ex = dict(extra_env or {})
        if size:
            ex['WF_WINDOW'] = size
        self.n = 0
        # another agent's editor may take the port between free_port() and our bind: then ours logs «не открыт» and
        # a connection would reach the other editor, so the port is trusted only after our own log says we hold it
        for attempt in range(4):
            mark = len(log_text())
            log = open(f'{W}/{tag}.log', 'w'), open(f'{W}/{tag}.err', 'w')
            self.proc = subprocess.Popen([EXE, '--control', str(self.port), '--hidden', *args], env=env(ex), stdout=log[0], stderr=log[1],
                                         creationflags=0x4000)
            held = None
            t0 = time.time()
            while held is None and time.time() - t0 < 120:
                if self.proc.poll() is not None:
                    raise RuntimeError(f'editor exited {self.proc.returncode}')
                for line in log_text()[mark:].splitlines():
                    if f'[{self.proc.pid}] порт управления 127.0.0.1:{self.port}' in line:
                        held = 'не открыт' not in line
                time.sleep(0.25)
            if held:
                break
            self.proc.kill()
            self.proc.wait(60)
            if held is None:
                raise RuntimeError('no control port line in the log')
            print(f'[{tag}] port {self.port} taken by another editor, trying another', flush=True)
            time.sleep(1)
            self.port = free_port()
        else:
            raise RuntimeError('no free control port')
        self.sock = socket.create_connection(('127.0.0.1', self.port), timeout=600)
        self.f = self.sock.makefile('rwb')
        print(f'[{tag}] pid {self.proc.pid} port {self.port}', flush=True)
        self.zoom = scale or 1.0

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
            raise RuntimeError(f"{cmd.get('cmd')}: {r['error']}")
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

    def ui(self):
        return self.call(cmd='ui')

    def rects(self):
        return (self.ui() or {}).get('rects') or {}

    def rect(self, name):
        return self.rects().get(name)

    def wait_rect(self, name, timeout=20):
        t0 = time.time()
        while time.time() - t0 < timeout:
            r = self.rect(name)
            if r:
                return r
            self.settle(2)
        raise RuntimeError(f'no rect {name}')

    def click_at(self, x, y, frames=4):
        self.inp({'move': [x, y]}, {'wait': 2}, {'click': 'left'}, frames=frames)

    def click(self, name, frames=4):
        r = self.wait_rect(name)
        self.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)

    def key(self, k, frames=4):
        self.inp({'key': k}, frames=frames)

    def app(self):
        return self.call(cmd='app', op='state')

    def wait_loaded(self, timeout=300):
        t0 = time.time()
        while time.time() - t0 < timeout:
            ok, s = self.try_call(cmd='status')
            if ok and s.get('loaded', s.get('ready')) and not self.app().get('start_screen'):
                return s
            time.sleep(0.5)
        raise RuntimeError('not loaded')

    def shot(self, name):
        p = f'{SHOTS}/{self.tag}_{name}.png'
        self.call(cmd='window_shot', path=p)
        return p

    def stop(self):
        try:
            self.sock.close()
        except OSError:
            pass
        if self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait(60)


def ground_alphas(path):
    """{material: set of blend alphas} over the displacement sides of a saved VMF."""
    import re
    out = {}
    t = open(path, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    for block in t.split('\t\tside\n')[1:]:
        if 'dispinfo' not in block:
            continue
        mat = re.search(r'"material" "([^"]+)"', block).group(1).upper()
        al = re.search(r'alphas\s*\{(.*?)\}', block, re.S)
        if al:
            out.setdefault(mat, set()).update(round(float(v)) for row in re.findall(r'"row\d+" "([^"]*)"', al.group(1)) for v in row.split())
    return out


FAILS = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)


def finish():
    if FAILS:
        print(f'{len(FAILS)} FAILED:', *FAILS, sep='\n  ')
        sys.exit(1)
    print('all ok')
