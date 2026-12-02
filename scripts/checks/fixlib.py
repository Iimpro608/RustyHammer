"""Sandbox editor for the checks of the owner's reports: an exe copy on a free port of WF_CHECK_PORTS, every data
path under WF_FIX_SB, driven through the control port and real input, stopped by its own PID.

    WF_FIX_EXE=<rusty-hammer.exe> WF_FIX_SB=<sandbox dir> python <check>.py
"""
import json, os, shutil, socket, subprocess, sys, time

import ownport

SB = os.environ.get('WF_FIX_SB') or os.path.join(os.environ.get('TEMP', '.'), 'wf_fix_sb')
EXE_SRC = os.environ.get('WF_FIX_EXE', '')
SHOTS = SB + '/shots'
MAPS = SB + '/maps'
_lo, _hi = (int(x) for x in os.environ.get('WF_CHECK_PORTS', '27980-27999').split('-'))


def env(extra=None):
    e = dict(os.environ)
    e.update({
        'WF_EDIT_BASE': SB + '/base', 'WF_AUTOSAVE_DIR': SB + '/autosave', 'WF_EDIT_DIR': SB + '/edit', 'WF_OUT_DIR': SB + '/out',
        'WF_OWNER_EDITS': SB + '/owner_edits.json', 'WF_SETTINGS': SB + '/settings.json', 'WF_PREFS': SB + '/prefs.json',
        'LOCALAPPDATA': SB + '/lad', 'WF_MAPS_DIR': MAPS, 'PYTHONIOENCODING': 'utf-8', 'WF_SCALE': '1.0',
    })
    for k, v in (extra or {}).items():
        if v is None:
            e.pop(k, None)
        else:
            e[k] = v
    return e


def setup(settings=None):
    """A clean sandbox (shots kept) and the exe copied into it; returns the exe path."""
    if not EXE_SRC or not os.path.isfile(EXE_SRC):
        sys.exit(f'FAIL WF_FIX_EXE does not name an editor: {EXE_SRC!r}')
    for d in ('autosave', 'edit', 'out', 'base', 'maps', 'lad'):
        shutil.rmtree(f'{SB}/{d}', ignore_errors=True)
    for d in ('autosave', 'edit', 'out', 'base', 'maps', 'lad', 'shots', 'bin'):
        os.makedirs(f'{SB}/{d}', exist_ok=True)
    for f in ('owner_edits.json', 'prefs.json'):
        if os.path.exists(f'{SB}/{f}'):
            os.remove(f'{SB}/{f}')
    s = {'tour_done': True, 'ui_scale': 1.0, 'preset_auto': True}
    s.update(settings or {})
    json.dump(s, open(SB + '/settings.json', 'w', encoding='utf-8'))
    exe = SB + '/bin/rhfix.exe'
    shutil.copy2(EXE_SRC, exe)
    return exe


def free_port():
    for p in range(_lo, _hi + 1):
        s = socket.socket()
        try:
            s.bind(('127.0.0.1', p))
            return p
        except OSError:
            continue
        finally:
            s.close()
    raise RuntimeError('no free port')


class Ed:
    def __init__(self, exe, tag, args=('--start',), extra_env=None):
        self.tag = tag
        err = f'{SB}/{tag}.err'

        def spawn(port):
            return subprocess.Popen([exe, '--control', str(port), '--hidden', *args], env=env(extra_env), stdout=open(f'{SB}/{tag}.out', 'w'),
                                    stderr=open(err, 'w'), creationflags=0x4000, cwd=SB)

        self.proc, self.port = ownport.launch(spawn, free_port, err)
        self.sock = socket.create_connection(('127.0.0.1', self.port), timeout=600)
        self.f = self.sock.makefile('rwb')
        self.n = 0
        print(f'[{tag}] pid {self.proc.pid} port {self.port}', flush=True)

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

    def status(self):
        return self.call(cmd='status')

    def settle(self, frames=3):
        self.call(cmd='input', steps=[{'wait': frames}])
        while self.call(cmd='status')['input_pending']:
            time.sleep(0.02)

    def inp(self, *steps, frames=3):
        self.call(cmd='input', steps=list(steps))
        self.settle(frames)

    def rects(self):
        return (self.call(cmd='ui') or {}).get('rects') or {}

    def rect(self, name):
        return self.rects().get(name)

    def wait_rect(self, name, timeout=20):
        t0 = time.time()
        last = None
        while time.time() - t0 < timeout:
            r = self.rect(name)
            if r and (r == last or time.time() - t0 > timeout - 2):
                return r
            last = r
            self.settle(1 if r else 2)
        raise RuntimeError(f'no rect {name}')

    def click_at(self, x, y, frames=4, button='left'):
        self.inp({'move': [x, y]}, {'wait': 2}, {'click': button}, frames=frames)

    def click(self, name, frames=4):
        r = self.wait_rect(name)
        self.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)

    def key(self, k, frames=4):
        self.inp({'key': k}, frames=frames)

    def wait_loaded(self, timeout=300):
        t0 = time.time()
        time.sleep(0.3)
        while time.time() - t0 < timeout:
            ok, s = self.try_call(cmd='status')
            if ok and s.get('loaded') and not s.get('start_screen') and not s.get('busy'):
                return s
            time.sleep(0.3)
        raise RuntimeError('not loaded')

    def new_map(self, name, **kw):
        d = f'{MAPS}/{name}'
        self.call(cmd='new_map', name=name, size=kw.get('size', 'small'), ground=kw.get('ground', 'grass'), time='day', dir=d, force=True)
        self.wait_loaded()
        return d

    def shot(self, name):
        p = f'{SHOTS}/{self.tag}_{name}.png'
        self.call(cmd='window_shot', path=p)
        return p

    def stop(self):
        try:
            self.call(cmd='quit')
        except Exception:
            pass
        try:
            self.sock.close()
        except OSError:
            pass
        try:
            self.proc.wait(20)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait(60)


FAILS = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)
    return c


def finish():
    print(f'FAILS: {len(FAILS)}')
    for f in FAILS:
        print('  -', f)
    sys.exit(1 if FAILS else 0)


def until(f, secs=10.0, step=0.2):
    end = time.time() + secs
    while True:
        v = f()
        if v or time.time() > end:
            return v
        time.sleep(step)
