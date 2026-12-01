"""Sandbox runs for the «Мир» checks: a renamed copy of the editor on a free port of 27920–27939 with
every path under scratchpad/sbworld, driven by real input over the control port, stopped by its own PID."""
import json, os, shutil, socket, subprocess, sys, time

import ownport

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
W = SB + '/sbworld'
SHOTS = W + '/shots'
# WF_EXE: check a published build instead of this branch's own
BUILT = os.environ.get('WF_EXE', SB + '/worldtarget/release/rusty-hammer.exe')
EXE = W + '/bin/wfworld.exe'
# WF_PY_ROOT: a copy of maps_src/widows_field with patched Python, to try a records change before it lands
PY_ROOT = os.environ.get('WF_PY_ROOT', 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field')
GEN = PY_ROOT + '/gen'
TOOLS = PY_ROOT + '/build_hammer/tools'
GEN_BUILD = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/rp_widowsfield_a1.vmf'
EDIT = W + '/edit/rp_widowsfield_a1.vmf'
FAILS = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)
    return c


def env(extra=None):
    e = dict(os.environ)
    e.update({
        'WF_EDIT_BASE': W + '/base', 'WF_AUTOSAVE_DIR': W + '/autosave', 'WF_EDIT_DIR': W + '/edit', 'WF_OUT_DIR': W + '/out',
        'WF_OWNER_EDITS': W + '/owner_edits.json', 'WF_SETTINGS': W + '/settings.json', 'WF_PREFS': W + '/prefs.json',
        'LOCALAPPDATA': W + '/lad', 'PYTHONIOENCODING': 'utf-8', 'WF_SOUND_VOLUME': '0',
        'WF_EDITS_PY': TOOLS + '/edits.py',
    })
    if extra:
        e.update(extra)
    return e


def fresh_sandbox():
    """The generator's map as the base, the working copy made from it by edits.py, no owner edits."""
    E = env()
    for d in (E['WF_EDIT_DIR'], E['WF_EDIT_BASE'], E['WF_OUT_DIR'], E['WF_AUTOSAVE_DIR'], W + '/maps'):
        shutil.rmtree(d, ignore_errors=True)
        os.makedirs(d)
    for f in (E['WF_OWNER_EDITS'],):
        if os.path.exists(f):
            os.remove(f)
    shutil.copyfile(GEN_BUILD, E['WF_EDIT_BASE'] + '/rp_widowsfield_a1.gen.vmf')
    r = subprocess.run([sys.executable, TOOLS + '/edits.py', 'open', '--no-launch'], capture_output=True, text=True, encoding='utf-8', env=E)
    check(r.returncode == 0 and os.path.exists(EDIT), f'edits.py open in the sandbox: {r.returncode} {r.stderr.strip()[-200:]}')


def settings(scale):
    os.makedirs(W, exist_ok=True)
    json.dump({'ui_scale': scale, 'tour_done': True, 'simple': False}, open(W + '/settings.json', 'w'))


def install_copy():
    os.makedirs(W + '/bin', exist_ok=True)
    shutil.copy2(BUILT, EXE)


def free_port():
    for p in range(27920, 27940):
        s = socket.socket()
        try:
            s.bind(('127.0.0.1', p))
            return p
        except OSError:
            continue
        finally:
            s.close()
    raise RuntimeError('no free port in 27920-27939')


class Ed:
    def __init__(self, tag, path, scale=1.0, shown=False, extra=None):
        """`shown`: a visible window; a hidden one is paced by the system and its frame times mean nothing."""
        settings(scale)
        if extra:
            s = json.load(open(W + '/settings.json'))
            s.update(extra)
            json.dump(s, open(W + '/settings.json', 'w'))
        self.scale = scale
        self.tag = tag
        self.log = f'{W}/{tag}.log'
        err = f'{W}/{tag}.err'

        def spawn(port):
            out = open(self.log, 'w'), open(err, 'w')
            return subprocess.Popen([EXE, '--control', str(port)] + ([] if shown else ['--hidden']) + ([path] if path else []), env=env(), stdout=out[0], stderr=out[1],
                                    creationflags=0x00004000)  # below normal priority

        self.proc, self.port = ownport.launch(spawn, free_port, err)
        self.n = 0
        self.sock = socket.create_connection(('127.0.0.1', self.port), timeout=900)
        self.f = self.sock.makefile('rwb')
        print(f'  [{tag}] pid {self.proc.pid} port {self.port}', flush=True)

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

    def wait_loaded(self, timeout=900):
        t0 = time.time()
        while time.time() - t0 < timeout:
            try:
                s = self.call(cmd='status')
                if s.get('loaded'):
                    for _ in range(10):
                        self.settle(3)
                        if self.call(cmd='ui').get('tour') is not None:
                            self.call(cmd='ui', tour=-1)
                    self.call(cmd='ui', help=False)
                    self.settle(3)
                    return s
            except RuntimeError:
                pass
            time.sleep(0.5)
        raise RuntimeError('not loaded')

    def settle(self, frames=3):
        while self.call(cmd='status')['input_pending']:
            time.sleep(0.02)
        self.call(cmd='input', steps=[{'wait': frames}])
        while self.call(cmd='status')['input_pending']:
            time.sleep(0.02)

    def inp(self, *steps, frames=4):
        self.call(cmd='input', steps=list(steps))
        self.settle(frames)

    def rects(self):
        return (self.call(cmd='ui') or {}).get('rects') or {}

    def rect(self, name):
        return self.rects().get(name)

    def center(self, name):
        r = self.rect(name)
        if r is None:
            raise RuntimeError(f'no rect {name}')
        return (r[0] + r[2]) / 2, (r[1] + r[3]) / 2

    def reveal(self, name, timeout=45):
        """Scrolls the «Мир» tab with the wheel until the widget is wholly inside it and stays there.

        Waits by the clock for the tab itself; a widget not drawn at all is looked for downwards first,
        and upwards once the list stops moving."""
        def look():
            rs = self.rects()
            # only the tab's own widgets scroll with it
            r, w = rs.get(name), rs.get('world:window') if name.startswith('world:') else None
            # the light bar floats over the left of the panel at large scales: keep the widget clear of it
            over = [x for n, x in rs.items() if n.startswith('light:') or n.startswith('group:row:')]
            hidden = r is not None and any(r[0] < o[2] + 8 and r[2] > o[0] - 8 and r[1] < o[3] + 8 and r[3] > o[1] - 8 for o in over)
            fits = r is not None and (w is None or (r[1] >= w[1] + 2 and r[3] <= w[3] - 8 and not hidden))
            # where the tab's content stands now: unchanged after a turn of the wheel means its end
            sig = tuple(sorted((n, round(x[1])) for n, x in rs.items() if n.startswith('world:') and n != 'world:window'))
            return r, w, hidden, fits, sig

        t0 = time.time()
        down, last, still = True, None, 0
        while time.time() - t0 < timeout:
            r, w, hidden, fits, sig = look()
            if fits:
                # egui eases the scroll in and may carry it past: only a widget that stays put counts
                self.settle(20)
                r, w, hidden, fits, sig = look()
                if fits:
                    return r
            if w is None:
                if not name.startswith('world:'):
                    return r
                time.sleep(0.2)
                continue
            if r is None:
                still = still + 1 if sig == last else 0
                last = sig
                if still >= 3:
                    down, still = not down, 0
                below, far = down, 3.0
            else:
                below = r[3] > w[3] - 8 or (hidden and r[1] > (w[1] + w[3]) / 2)
                # one wheel notch moves about 60 points; far off widgets (under the open sky list) take bigger turns
                far = 2.0 if hidden else max(2.0, min(20.0, (r[1] - w[3] if below else w[1] - r[1]) / 60))
            self.inp({'move': [(w[0] + w[2]) / 2, (w[1] + w[3]) / 2]}, {'wheel': -far if below else far}, frames=4)
        return self.rect(name)
    def click(self, name, frames=6):
        self.reveal(name)
        x, y = self.center(name)
        self.inp({'move': [x, y]}, {'wait': 2}, {'click': 'left'}, frames=frames)

    def drag(self, a, b, steps=8, frames=8):
        st = [{'move': list(a)}, {'wait': 2}, {'press': 'left'}, {'wait': 2}]
        for k in range(1, steps + 1):
            t = k / steps
            st += [{'move': [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]}, {'wait': 1}]
        st += [{'release': 'left'}]
        self.inp(*st, frames=frames)

    def key(self, k, ctrl=False, frames=6):
        if ctrl:
            self.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=frames)
        else:
            self.inp({'key': k}, frames=frames)

    def world_tile(self, frames=10):
        """The «Мир» tile of the «Свет» row, clicked in its middle: the light bar sits just under the row."""
        t = self.rect('tool:Мир')
        if t is None:
            raise RuntimeError('no rect tool:Мир')
        self.inp({'move': [(t[0] + t[2]) / 2, (t[1] + t[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=frames)

    def world(self, **kw):
        return self.call(cmd='world', **kw)

    def shot(self, name):
        os.makedirs(SHOTS, exist_ok=True)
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


def part(info, code):
    return next(p for p in info['parts'] if p['code'] == code)


def keys(info, code):
    return part(info, code).get('keys') or {}


def saved_bytes(ed, name):
    """The map as the editor writes it, through a copy that is gone right after: each copy of Widows Field
    is 28 MB, an agent keeps at most two."""
    path = W + '/maps/' + name
    ed.call(cmd='save', path=path)
    try:
        return open(path, 'rb').read()
    finally:
        os.remove(path)


def tidy(root):
    """A passed check leaves only its shots and logs; a failed one keeps the whole sandbox to look into."""
    for dp, dirs, files in os.walk(root, topdown=False):
        if os.path.relpath(dp, root).split(os.sep)[0] == 'shots':
            continue
        for f in files:
            if not f.endswith(('.log', '.err', '.txt')):
                try:
                    os.remove(os.path.join(dp, f))
                except OSError:
                    pass
        if dp != root:
            try:
                os.rmdir(dp)
            except OSError:
                pass


def done():
    print('FAILS', len(FAILS))
    for f in FAILS:
        print(' -', f)
    if not FAILS:
        tidy(W)
    sys.exit(1 if FAILS else 0)
