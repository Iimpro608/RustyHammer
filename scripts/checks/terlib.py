"""Sandbox runs for the terrain checks: a renamed copy on port 27860 with every path under sbter, stopped by its own PID."""
import json, os, shutil, socket, subprocess, sys, time

import ownport

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
W = os.environ.get('TER_SB') or SB + '/sbter'
SHOTS = W + '/shots'
PORT = int(os.environ.get('TER_PORT', '27860'))
BUILT = os.environ.get('TER_EXE') or SB + '/terraintarget/release/rusty-hammer.exe'
EXE = W + '/bin/wfter.exe'


def env(extra=None):
    e = dict(os.environ)
    e.update({
        'WF_EDIT_BASE': W + '/base', 'WF_AUTOSAVE_DIR': W + '/autosave', 'WF_EDIT_DIR': W + '/edit', 'WF_OUT_DIR': W + '/out',
        'WF_OWNER_EDITS': W + '/owner_edits.json', 'WF_SETTINGS': W + '/settings.json', 'WF_PREFS': W + '/prefs.json',
        'LOCALAPPDATA': W + '/lad', 'WF_BACKUP_DIR': W + '/backup', 'PYTHONIOENCODING': 'utf-8',
    })
    # the patched Python copies (scripts/py patches), when they are there
    if os.path.exists(SB + '/py/edits_sb.py'):
        e['WF_EDITS_PY'] = SB + '/py/edits_sb.py'
    e.pop('WF_SCALE', None)
    if os.environ.get('TER_SCALE'):
        e['WF_SCALE'] = os.environ['TER_SCALE']
    if extra:
        e.update(extra)
    return e


def install_copy(src=BUILT):
    os.makedirs(W + '/bin', exist_ok=True)
    shutil.copy2(src, EXE)


class Ed:
    def __init__(self, tag, extra_env=None, args=(), fresh_exe=True, keep_autosave=False):
        if fresh_exe:
            install_copy()
        # an autosave left by an earlier run opens the recovery window over the map and takes the clicks
        if not keep_autosave and os.path.isdir(W + '/autosave'):
            for f in os.listdir(W + '/autosave'):
                if f.endswith(('.autosave.vmf', '.crash.vmf')):
                    os.remove(W + '/autosave/' + f)
        self.tag = tag
        log = open(f'{W}/{tag}.log', 'w'), open(f'{W}/{tag}.err', 'w')
        self.proc = ownport.start(lambda: subprocess.Popen([EXE, '--control', str(PORT), '--hidden', *args], env=env(extra_env), stdout=log[0], stderr=log[1]), tag)
        self.n = 0
        ownport.wait(self.proc, PORT, f'{W}/{tag}.err', 180)
        self.sock = socket.create_connection(('127.0.0.1', PORT), timeout=600)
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
            raise RuntimeError(f"{cmd.get('cmd')}: {r['error']}")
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

    def opened(self, timeout=180, calm=1.0):
        """A map just opened or made is in: loaded, nothing running, a fresh history (an earlier map stays
        `loaded` until the new one replaces it), then `calm` seconds of wall clock for the first frames."""
        t0 = time.time()
        while time.time() - t0 < timeout:
            ok, s = self.try_call(cmd='status')
            if ok and s.get('loaded') and not s.get('busy') and not s.get('undo') and not s.get('input_pending'):
                time.sleep(calm)
                return s
            time.sleep(0.25)
        raise RuntimeError('the map did not open')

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
        if r is None:
            raise RuntimeError(f'no rect {name}')
        self.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)

    def key(self, k, frames=4):
        self.inp({'key': k}, frames=frames)

    def window(self):
        """Window size in logical pixels. Not from the ui rects: a clipped scroll area reports rects below the window."""
        if not hasattr(self, '_win'):
            import struct
            p = f'{SHOTS}/{self.tag}__size.png'
            self.call(cmd='window_shot', path=p)
            with open(p, 'rb') as f:
                w, h = struct.unpack('>II', f.read(24)[16:24])
            os.remove(p)
            k = float(os.environ.get('TER_SCALE') or 1)
            self._win = (w / k, h / k)
        return self._win

    def centre(self):
        w, h = self.window()
        return w / 2, h / 2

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
            self.proc.wait(10)


FAILS = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)
