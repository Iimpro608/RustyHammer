"""Sandbox runs for the «Новая карта» checks: a renamed exe copy on a free port of 27940–27959, every data path
under scratchpad/sbnew, driven through the control port and real input events, stopped by its own PID."""
import glob, json, os, shutil, socket, subprocess, sys, time

import ownport

# WF_NM_SB: a sandbox of one's own
SB = os.environ.get('WF_NM_SB', 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad')
W = SB + '/sbnew'
SHOTS = W + '/shots'
MAPS = W + '/maps'
BUILT = SB + '/newtarget/release/rusty-hammer.exe'
EXE = W + '/bin/wfnew.exe'
# each agent checks on its own range, e.g. WF_CHECK_PORTS=27980-27999
_lo, _hi = (int(x) for x in os.environ.get('WF_CHECK_PORTS', '27940-27959').split('-'))
PORTS = range(_lo, _hi + 1)


def env(extra=None):
    e = dict(os.environ)
    e.update({
        'WF_EDIT_BASE': W + '/base', 'WF_AUTOSAVE_DIR': W + '/autosave', 'WF_EDIT_DIR': W + '/edit', 'WF_OUT_DIR': W + '/out',
        'WF_OWNER_EDITS': W + '/owner_edits.json', 'WF_SETTINGS': W + '/settings.json', 'WF_PREFS': W + '/prefs.json',
        'LOCALAPPDATA': W + '/lad', 'WF_MAPS_DIR': MAPS, 'PYTHONIOENCODING': 'utf-8',
    })
    for k, v in (extra or {}).items():
        if v is None:
            e.pop(k, None)
        else:
            e[k] = v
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
    raise RuntimeError('no free port in 27940-27959')


def log_text():
    out = ''
    for f in glob.glob(W + '/lad/**/rusty-hammer.log', recursive=True):
        out += open(f, encoding='utf-8', errors='replace').read()
    return out


class Ed:
    def __init__(self, tag, extra_env=None, args=('--start',), scale=None, size=None):
        self.tag = tag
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
        err = f'{W}/{tag}.err'

        def spawn(port):
            log = open(f'{W}/{tag}.log', 'w'), open(err, 'w')
            return subprocess.Popen([EXE, '--control', str(port), '--hidden', *args], env=env(ex), stdout=log[0], stderr=log[1],
                                    creationflags=0x4000)

        self.proc, self.port = ownport.launch(spawn, free_port, err)
        self.n = 0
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
        """The rect once it stays put from one frame to the next: a window, menu or popup is placed only after
        its first frame, and a click at its first rect lands on whatever was under it."""
        t0 = time.time()
        last = None
        while time.time() - t0 < timeout:
            r = self.rect(name)
            if r and (r == last or time.time() - t0 > timeout - 2):
                return r
            last = r
            self.settle(1 if r else 2)
        raise RuntimeError(f'no rect {name}')

    def click_at(self, x, y, frames=4):
        self.inp({'move': [x, y]}, {'wait': 2}, {'click': 'left'}, frames=frames)

    def click(self, name, frames=4):
        r = self.wait_rect(name)
        # a row of the «Строить» card may lie below the fold of its scroll area: marks are not clipped
        if r and name.startswith(('build:', 'prop:')) and name != 'build:view':
            r = self.scroll_to(r, name)
        elif r and name.startswith('thing:') and name != 'thing:panel':
            if self.scroll_to(r, name, area='thing:panel') != r:
                # the wheel scrolls smoothly: the tile is clicked where it comes to rest
                r = self.wait_rect(name)
        self.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)

    def scroll_to(self, r, name, area='build:view', tries=30):
        for _ in range(tries):
            v = self.rect(area)
            if v is None or (v[1] - 1 <= r[1] and r[3] <= v[3] + 1):
                return r
            self.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 2}, {'wheel': -2 if r[3] > v[3] else 2}, frames=4)
            r = self.rect(name) or r
        return r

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


def other_disk_checks():
    """With WF_GAME_OTHER_DISK=1 (links fail but on the game's disk, as with the game on another disk): every stand-in
    went where WF_STANDIN_WANT says ('near': WF_GAME_DISK_DIR, 'copy': VPKs copied) and nothing of ours is left."""
    if os.environ.get('WF_GAME_OTHER_DISK') != '1':
        return
    want = os.environ.get('WF_STANDIN_WANT', 'near')
    near = os.path.normcase(os.path.normpath(os.environ.get('WF_GAME_DISK_DIR', '')))
    text = ''
    for f in glob.glob(W + '/lad/**/rusty-hammer.log', recursive=True):
        text += open(f, encoding='utf-8', errors='replace').read()
    made = [l for l in text.splitlines() if 'папка игры для сборки:' in l]
    for l in made:
        print('  ', l.split('] ', 1)[-1])
    if want == 'near':
        ok = made and all(near in os.path.normcase(os.path.normpath(l.split(': ', 1)[1].rsplit(' (', 1)[0])) and 'near: true' in l for l in made)
    else:
        ok = made and all('Copy' in l for l in made)
    check(bool(ok), f'with the game on another disk every stand-in is made {want}: {len(made)} made')
    check(not os.path.exists(near) or not os.listdir(near), f'nothing of ours is left on the game\'s disk: {near}')


def finish():
    if FAILS:
        print(f'{len(FAILS)} FAILED:', *FAILS, sep='\n  ')
        sys.exit(1)
    print('all ok')
