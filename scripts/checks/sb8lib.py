"""Sandbox editor runs for checks: start a renamed copy on port 27735 with every path under sb8, drive it, stop it by its own PID."""
import json, os, shutil, socket, subprocess, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
# SB8_DIR and SB8_PORT run the same checks in a second sandbox while this one is busy
W = os.environ.get('SB8_DIR') or SB + '/sb8'
SHOTS = W + '/shots'
PORT = int(os.environ.get('SB8_PORT') or 27735)
BUILT = SB + '/rusttarget/release/rusty-hammer.exe'
EXE = W + '/bin/wfqa.exe'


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
    shutil.copy2(src, EXE)


class Ed:
    def __init__(self, tag, extra_env=None, args=()):
        self.tag = tag
        log = open(f'{W}/{tag}.log', 'w'), open(f'{W}/{tag}.err', 'w')
        self.proc = subprocess.Popen([EXE, '--control', str(PORT), '--hidden', *args], env=env(extra_env), stdout=log[0], stderr=log[1])
        self.n = 0
        t0 = time.time()
        while True:
            try:
                self.sock = socket.create_connection(('127.0.0.1', PORT), timeout=600)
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
            raise RuntimeError(f"{cmd.get('cmd')}: {r['error']}")
        return r['result']

    def try_call(self, **cmd):
        try:
            return True, self.call(**cmd)
        except RuntimeError as e:
            return False, str(e)

    def full(self):
        """The «Полный» interface: «Простой» hides the light bar while the light is flat, and the Вид/Слои menus."""
        if self.rect('menu:Вид'):
            return
        m = self.rect('mode')
        self.click_at(m[0] + (m[2] - m[0]) * 0.75, (m[1] + m[3]) / 2, frames=8)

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
        r = ((self.ui() or {}).get('rects') or {}).get(name)
        if r is None and name.startswith(('light:', 'listen:')) and (lambda s: s[0] and s[1].get('loaded'))(self.try_call(cmd='status')):
            # the light bar sits in the «Свет» row of the tool strip: key 4 opens it
            self.key('4', frames=6)
            r = ((self.ui() or {}).get('rects') or {}).get(name)
        return r

    def click_at(self, x, y, frames=4):
        self.inp({'move': [x, y]}, {'wait': 2}, {'click': 'left'}, frames=frames)

    def click(self, name, frames=4):
        r = self.rect(name)
        if r is None:
            raise RuntimeError(f'no rect {name}')
        self.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)

    def key(self, k, frames=4):
        self.inp({'key': k}, frames=frames)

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
            # a loaded machine can take a while to tear the process down; the port stays held until then
            self.proc.wait(60)


FAILS = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)
