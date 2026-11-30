"""Sandbox editor runs for the «Оптимизация» checks: a renamed copy with every path under sbopt, on a free
control port in 27960–27979 that its own log confirms, stopped by its own PID only."""
import json, os, shutil, socket, subprocess, sys, time

import ownport

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
W = SB + '/sbopt'
SHOTS = W + '/shots'
BUILT = SB + '/opttarget/release/rusty-hammer.exe'
EXE = W + '/bin/wfopt.exe'
REAL_EDIT = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/edit/rp_widowsfield_a1.vmf'
REAL_OUT = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/out'
BELOW_NORMAL = 0x00004000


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


def prepare(fresh_map=False):
    """The exe copy, and copies of the map and of its last build (read only from the owner's folders)."""
    for d in ('bin', 'edit', 'base', 'out', 'shots', 'lad', 'autosave'):
        os.makedirs(f'{W}/{d}', exist_ok=True)
    shutil.copy2(BUILT, EXE)
    if fresh_map or not os.path.exists(W + '/edit/rp_widowsfield_a1.vmf'):
        shutil.copy2(REAL_EDIT, W + '/edit/rp_widowsfield_a1.vmf')
        shutil.copy2(REAL_EDIT, W + '/base/rp_widowsfield_a1.vmf')
    if not os.path.exists(W + '/out/rp_wf_edit.bsp'):
        for f in ('rp_wf_edit.bsp', 'vbsp.log', 'rp_wf_edit.log'):
            if os.path.exists(f'{REAL_OUT}/{f}'):
                shutil.copy2(f'{REAL_OUT}/{f}', f'{W}/out/{f}')


def free_port():
    for p in range(27960, 27980):
        s = socket.socket()
        try:
            s.bind(('127.0.0.1', p))
            return p
        except OSError:
            continue
        finally:
            s.close()
    raise RuntimeError('no free port in 27960-27979')


class Ed:
    def __init__(self, tag, scale=1.0, extra_env=None, args=()):
        self.tag = tag
        logf = W + '/lad/RustyHammer/rusty-hammer.log'
        if os.path.exists(logf):
            os.remove(logf)
        ex = {'WF_SCALE': str(scale)}
        ex.update(extra_env or {})
        err = f'{W}/{tag}.err'

        def spawn(port):
            out = open(f'{W}/{tag}.out', 'w'), open(err, 'w')
            return subprocess.Popen([EXE, '--control', str(port), '--hidden', *args], env=env(ex), stdout=out[0], stderr=out[1], creationflags=BELOW_NORMAL)

        self.proc, self.port = ownport.launch(spawn, free_port, err)
        self.n = 0
        self.sock = socket.create_connection(('127.0.0.1', self.port), timeout=900)
        self.f = self.sock.makefile('rwb')
        print(f'editor pid {self.proc.pid} port {self.port}', flush=True)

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

    def wait_loaded(self, timeout=600):
        t0 = time.time()
        while time.time() - t0 < timeout:
            ok, s = self.try_call(cmd='status')
            if ok and s.get('loaded', s.get('ready')):
                for _ in range(20):
                    self.settle(3)
                    if self.ui().get('tour') is not None:
                        self.call(cmd='ui', tour=-1)
                        self.settle(3)
                        break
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

    def wait_rect(self, name, frames=120):
        for _ in range(frames // 4):
            r = self.rect(name)
            if r:
                return r
            self.settle(4)
        return None

    def click_at(self, x, y, frames=4):
        self.inp({'move': [x, y]}, {'wait': 2}, {'click': 'left'}, frames=frames)

    def click(self, name, frames=4):
        r = self.wait_rect(name, 40)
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
            self.proc.wait(60)


TOOLS = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools'


def compile_vmf(vmf, workdir, name):
    """vbsp++ with the real build's flags on a copy of `vmf` (editor keys taken out, as «Собрать» does),
    6 threads, below normal priority. Returns (lumps, leaked, seconds, log text)."""
    sys.path[:0] = [TOOLS, 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen', os.path.dirname(os.path.abspath(__file__))]
    import buildmodes as B
    from bsp_lumps import lumps
    os.makedirs(workdir, exist_ok=True)
    base = os.path.join(workdir, name)
    for ext in ('.bsp', '.lin', '.prt', '.log'):
        if os.path.exists(base + ext):
            os.remove(base + ext)
    text = open(vmf, encoding='utf-8', errors='replace').read()
    open(base + '.vmf', 'w', encoding='utf-8', newline='').write(B.compile_text(text))
    args = B.tool_args('vbsp', base, 'full')
    if '-threads' in args:
        args[args.index('-threads') + 1] = '6'
    t = time.time()
    r = subprocess.run(args, capture_output=True, text=True, errors='replace', cwd=workdir, creationflags=BELOW_NORMAL)
    log = r.stdout + r.stderr
    open(base + '.vbsp.txt', 'w', encoding='utf-8').write(log)
    leaked = os.path.exists(base + '.lin') or 'LEAKED' in log.upper()
    L = lumps(base + '.bsp') if os.path.exists(base + '.bsp') else None
    return L, leaked, round(time.time() - t, 1), log


FAILS = []


def check(c, msg):
    print(('ok   ' if c else 'FAIL ') + msg, flush=True)
    if not c:
        FAILS.append(msg)
    return c


def done():
    print('FAILS:', len(FAILS))
    for f in FAILS:
        print('  -', f)
    sys.exit(1 if FAILS else 0)


def wait(e, get, pred, what, timeout=600, step=1.0):
    """Polls `get(e)` by the clock until `pred` holds."""
    t = time.time()
    while time.time() - t < timeout:
        v = get(e)
        if pred(v):
            return v
        time.sleep(step)
    raise RuntimeError(f'timed out: {what}')


def into_view(e, mark):
    """Wheels the «Что тяжёлое» list until `mark` lies inside the window, under its fixed head."""
    for _ in range(80):
        w, r = e.rect('opt:win'), e.rect(mark)
        if r is None or w is None:
            return None
        heat = e.rect('opt:heat')
        top, bot = max(w[1] + 150, heat[3] + 6 if heat else 0), w[3] - 8
        if r[1] >= top and r[3] <= bot:
            # the wheel scrolls smoothly: the row counts only once it has stopped
            e.settle(8)
            if e.rect(mark) == r:
                return r
            continue
        e.inp({'move': [(w[0] + w[2]) / 2, (top + bot) / 2]}, {'wheel': 2 if r[1] < top else -2}, frames=4)
    return e.rect(mark)


def click_seen(e, mark, frames=8):
    r = into_view(e, mark)
    if r is None:
        raise RuntimeError(f'no rect {mark}')
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)


def _lump(data, i):
    import struct
    ofs, ln, _ver, cc = struct.unpack_from('<iii4s', data, 8 + 16 * i)
    if cc != b'\0\0\0\0':
        raise ValueError(f'lump {i} is compressed')
    return data[ofs:ofs + ln]


def static_props(bsp):
    """{model: copies} of the static prop game lump of a BSP whose lumps are not compressed."""
    import struct
    data = open(bsp, 'rb').read()
    game = _lump(data, 35)
    for k in range(struct.unpack_from('<i', game, 0)[0]):
        ident, flags, _ver, fo, fl = struct.unpack_from('<4sHHii', game, 4 + 16 * k)
        if ident[::-1] != b'sprp':
            continue
        if flags & 1:
            raise ValueError('static props are compressed')
        d = data[fo:fo + fl]
        n = struct.unpack_from('<i', d, 0)[0]
        names = [d[4 + 128 * i:4 + 128 * (i + 1)].split(b'\0')[0].decode('latin1').lower().replace('\\', '/') for i in range(n)]
        p = 4 + 128 * n
        p += 4 + 2 * struct.unpack_from('<i', d, p)[0]
        count = struct.unpack_from('<i', d, p)[0]
        p += 4
        out = dict.fromkeys(names, 0)
        stride = (len(d) - p) // count if count else 0
        for i in range(count):
            # origin, angles, then the model's index in the names
            out[names[struct.unpack_from('<H', d, p + i * stride + 24)[0]]] += 1
        return out
    return {}


def pak_names(bsp):
    """Lower-case names of the files packed into a BSP."""
    import io, zipfile
    return {n.lower() for n in zipfile.ZipFile(io.BytesIO(_lump(open(bsp, 'rb').read(), 40))).namelist()}
