"""Access keys, end to end: a build with the `licensed` feature against a key server of its own.

Everything lives in WF_LIC_DIR (a sandbox); the key server is a test build of rh-license (cargo feature `rig`:
`key bind` puts another computer on a key, `key permit` signs a permit for another computer or for a few
seconds) and listens on 127.0.0.1 at the port built into the editor. The editor is driven only by real input
on its key screen; port commands set the scene up and read the result.

Asserted, each by what the editor or the server ends with, not by what it says:
  - without a key only the key screen is up: a new map and opening a map are refused, nothing is written;
  - a key with a typo and an unknown key give their reasons and open nothing;
  - the right key opens the editor; a map is made and saved; a restart with the server down still works;
  - the computer's id is the hash of MachineGuid and the system volume's serial, worked out here on its own;
  - a key already on another computer is refused with «уже используется на другом компьютере»; after
    `key free` the same key works here;
  - a permit that runs out while a map is open: the map stays, it can be saved, nothing new opens; the key
    checked again brings the editor back;
  - a revoked key: the next renewal (a restart) takes access away;
  - a copy of the whole program folder and the whole data folder of another computer (its permit inside)
    opens no map here, and its key is refused for this computer;
  - a clock turned back past what the editor saw closes it;
  - the key screen's texts are not cut or overlapping, in Russian and English (WF_LANG=en: no Russian left).

    python -I scripts/checks/license_flow.py     (env WF_LIC_EXE, WF_LIC_RIG, WF_LIC_SERVER, WF_LIC_DIR,
                                                   WF_LIC_PORT, WF_SCALE, WF_LANG)
"""
import glob, hashlib, json, os, shutil, socket, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ownport

POPEN = subprocess.Popen

sys.stdout.reconfigure(encoding='utf-8', errors='replace')

W = os.environ['WF_LIC_DIR'].replace('\\', '/')
BUILT = os.environ['WF_LIC_EXE']
RIG = os.environ['WF_LIC_RIG']
SERVER_SRC = os.environ['WF_LIC_SERVER']  # a server folder whose signing key and certificate the editor was built with
LPORT = int(os.environ.get('WF_LIC_PORT', '42415'))
SCALE = os.environ.get('WF_SCALE', '1.0')
LANG = os.environ.get('WF_LANG', 'ru').lower()
EN = LANG == 'en'
TAG = f'{LANG}_{SCALE}'
SHOTS = f'{W}/shots'
CONTROL = range(42430, 42460)
SALT = 'rusty-hammer/device/v1'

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


def until(fn, secs=20.0, step=0.2):
    end = time.time() + secs
    while True:
        try:
            v = fn()
        except (RuntimeError, OSError, KeyError, TypeError):
            v = None
        if v or time.time() > end:
            return v
        time.sleep(step)


# ------------------------------------------------------------------------------------------ this computer

def machine_id():
    """What the editor hashes, read here the way the editor reads it: one registry value, read only, and the
    serial of the volume Windows is on."""
    import ctypes, winreg
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r'SOFTWARE\Microsoft\Cryptography', 0, winreg.KEY_READ | winreg.KEY_WOW64_64KEY) as k:
        guid = winreg.QueryValueEx(k, 'MachineGuid')[0].strip()
    buf = ctypes.create_unicode_buffer(260)
    ctypes.windll.kernel32.GetWindowsDirectoryW(buf, 260)
    serial = ctypes.c_uint32()
    ok = ctypes.windll.kernel32.GetVolumeInformationW(ctypes.c_wchar_p(buf.value[:3]), None, 0, ctypes.byref(serial), None, None, None, 0)
    assert ok, 'GetVolumeInformationW'
    text = SALT + '\n' + guid + '\n' + f'{serial.value:08x}'
    return hashlib.sha256(text.lower().encode()).hexdigest()


OTHER_PC = hashlib.sha256(b'another computer').hexdigest()


# ------------------------------------------------------------------------------------------ key server

class Keys:
    def __init__(self):
        self.dir = f'{W}/server'
        shutil.rmtree(self.dir, ignore_errors=True)
        os.makedirs(self.dir + '/data')
        for n in ('signing.pk8', 'tls'):
            s = f'{SERVER_SRC}/data/{n}'
            (shutil.copytree if os.path.isdir(s) else shutil.copy2)(s, f'{self.dir}/data/{n}')
        self.proc = None

    def cmd(self, *args):
        # the real Popen: a permit is also made from inside ownport's editor start, which wraps Popen for editors
        p = POPEN([RIG, '--folder', self.dir, *args], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding='utf-8',
                  errors='replace')
        out, err = p.communicate(timeout=60)
        if p.returncode != 0:
            raise RuntimeError(f'rh-license {" ".join(args)}: {err.strip()}')
        return out.strip()

    def start(self):
        s = socket.socket()
        try:
            s.bind(('127.0.0.1', LPORT))
        finally:
            s.close()
        self.err = f'{W}/server_{int(time.time() * 1000)}.err'
        self.proc = subprocess.Popen([RIG, '--folder', self.dir, '--port', str(LPORT)], stdout=subprocess.DEVNULL,
                                     stderr=open(self.err, 'w', encoding='utf-8'), creationflags=0x4000)
        ok = until(lambda: self.listening() or self.proc.poll() is not None, 30)
        if not ok or self.proc.poll() is not None:
            raise RuntimeError('key server did not start: ' + open(self.err, encoding='utf-8', errors='replace').read())

    def listening(self):
        try:
            socket.create_connection(('127.0.0.1', LPORT), timeout=1).close()
            return True
        except OSError:
            return False

    def stop(self):
        if self.proc and self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait(30)
        self.proc = None

    def devices(self, key):
        return self.cmd('key', 'show', key)


# ------------------------------------------------------------------------------------------ editor

def make_pc(name):
    """A computer's two folders: the program folder (the editor's exe) and the data folder (LOCALAPPDATA)."""
    base = f'{W}/{name}'
    shutil.rmtree(base, ignore_errors=True)
    os.makedirs(base + '/program')
    shutil.copy2(BUILT, base + '/program/rusty-hammer.exe')
    os.makedirs(base + '/lad/RustyHammer')
    json.dump({'tour_done': True}, open(base + '/settings.json', 'w', encoding='utf-8'))
    return base


def data_dir(base):
    return f'{base}/lad/RustyHammer'


class Ed:
    def __init__(self, base, args=(), prep=None):
        e = dict(os.environ)
        e.pop('WF_DATA_DIR', None)
        e.update({'LOCALAPPDATA': base + '/lad', 'WF_SETTINGS': base + '/settings.json', 'WF_PREFS': base + '/prefs.json',
                  'WF_AUTOSAVE_DIR': base + '/autosave', 'WF_EDIT_DIR': base + '/edit', 'WF_EDIT_BASE': base + '/base',
                  'WF_OUT_DIR': base + '/out', 'WF_OWNER_EDITS': base + '/owner_edits.json', 'WF_MAPS_DIR': W + '/maps',
                  'WF_BACKUP_DIR': base + '/backups', 'WF_WINDOW': '1280x800', 'WF_SCALE': SCALE, 'WF_LANG': LANG})
        err = f'{base}/ed_{int(time.time() * 1000)}.err'
        exe = base + '/program/rusty-hammer.exe'

        def spawn(port):
            # called once a GPU slot is ours: a short permit made here is not spent waiting for one
            if prep:
                prep()
            return subprocess.Popen([exe, '--control', str(port), '--hidden', '--start', *args], env=e, stdout=subprocess.DEVNULL,
                                    stderr=open(err, 'w'), creationflags=0x4000)

        self.proc, self.port = ownport.launch(spawn, lambda: free(CONTROL), err)
        self.err = err
        self.n = 0
        self.sock = socket.create_connection(('127.0.0.1', self.port), timeout=600)
        self.f = self.sock.makefile('rwb')
        if EN:
            self.call(cmd='ui', lines=True)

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
            return self.call(**cmd)
        except RuntimeError as e:
            return {'error': str(e)}

    def settle(self, frames=3):
        while self.call(cmd='status')['input_pending']:
            time.sleep(0.02)
        self.call(cmd='input', steps=[{'wait': frames}])
        while self.call(cmd='status')['input_pending']:
            time.sleep(0.02)

    def inp(self, *steps, frames=3):
        self.call(cmd='input', steps=list(steps))
        self.settle(frames)

    def lic(self):
        return self.call(cmd='status').get('license') or {}

    def rects(self):
        return self.call(cmd='ui').get('rects') or {}

    def click(self, name):
        r = until(lambda: self.rects().get(name), 10)
        if not r:
            raise RuntimeError(f'no {name} on screen')
        self.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=4)

    def type_key(self, text, field='license:key'):
        # a field typed into on the editor's first frames loses the text: wait for it to stand still
        until(lambda: self.rects().get(field), 20)
        self.settle(20)
        a = self.rects().get(field)
        self.settle(5)
        until(lambda: self.rects().get(field) == a or None, 5)
        self.click(field)
        self.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'key': 'Backspace'}, frames=2)
        self.inp({'text': text}, frames=3)
        n = self.lic().get('typed') or [0, 0]
        if n[0 if field == 'license:key' else 1] != len(text):
            print(f'  (typed {n}, meant {len(text)}: once more)', flush=True)
            self.click(field)
            self.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'key': 'Backspace'}, frames=2)
            self.inp({'text': text}, frames=3)

    def shot(self, name):
        p = f'{SHOTS}/{TAG}_{name}.png'
        self.call(cmd='window_shot', path=p)
        return p

    def quit(self):
        try:
            self.call(cmd='quit')
        except (RuntimeError, OSError):
            pass
        try:
            self.proc.wait(60)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait(30)

    def kill(self):
        if self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait(30)


def answered(e):
    """The key screen once the server's answer (or its absence) is in."""
    return until(lambda: (lambda l: l if not l.get('busy') else None)(e.lic()), 30)


def refused(e, what):
    r = e.try_call(**what)
    return 'error' in r and 'доступ' in r['error']


def new_map(e, name):
    d = f'{W}/maps/{name}_{TAG}'
    shutil.rmtree(d, ignore_errors=True)
    r = e.try_call(cmd='new_map', name=name, size='small', ground='grass', time='day', dir=d, force=True)
    if 'error' in r:
        return None, r['error']
    s = until(lambda: (lambda s: s if s.get('loaded') or s.get('state') == 'ready' else None)(e.call(cmd='status')), 300)
    return (s and s.get('file')), None


def give_permit(keys, key, device, pc, secs):
    """A permit of `secs` seconds from now, written where the editor reads it."""
    permit = json.loads(keys.cmd('key', 'permit', key, device, str(secs)))
    json.dump(permit, open(data_dir(pc) + '/license.json', 'w', encoding='utf-8'))


def drop_map():
    """A floor and one oil drum high above it."""
    from assetslib import box, WALL
    d = f'{W}/maps/drop_{TAG}'
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    vmf = ('versioninfo\n{\n\t"editorversion" "400"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
           'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n'
           + box(-512, -512, -16, 1024, 1024, 0, WALL, 2) + '}\n'
           'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "0 0 8"\n}\n'
           'entity\n{\n\t"id" "900"\n\t"classname" "prop_physics"\n\t"model" "models/props_c17/oildrum001.mdl"\n\t"angles" "0 0 0"\n'
           '\t"spawnflags" "0"\n\t"origin" "256 256 4000"\n}\n')
    p = f'{d}/drop.vmf'
    open(p, 'w', newline='\r\n').write(vmf)
    return p


def vmf_origins(path):
    """id -> origin of every entity in a VMF file."""
    import re
    out = {}
    for m in re.finditer(r'entity\s*\{\s*"id"\s*"(\d+)"(.*?)\n\}', open(path, encoding='utf-8').read(), re.S):
        o = re.search(r'"origin"\s*"([^"]*)"', m.group(2))
        if o:
            out[int(m.group(1))] = o.group(1)
    return out


FIT = []


def fit(e, where):
    """The audit of the shapes about to be painted: cut and overlapping texts; in English, Russian lines left."""
    e.settle(4)
    time.sleep(0.15)
    t = e.call(cmd='ui').get('texts') or {}
    cut, over = t.get('cut') or [], t.get('overlap') or []
    ru = []
    if EN:
        import re
        ru = sorted({s for s in t.get('lines') or [] if re.search('[Ѐ-ӿ]', s)})
    FIT.append((where, len(cut), len(over), ru))
    check(not cut and not over, f'{where}: no text cut or over another ({len(cut)} cut, {len(over)} over)' + ('' if not cut else f' {cut[0].get("text")!r}'))
    if EN:
        check(not ru, f'{where}: no Russian left in English ({ru[:3]})')
    return e.shot(where)


def on_screen(e):
    u = e.call(cmd='ui')
    return u.get('screen'), u.get('rects') or {}


# ------------------------------------------------------------------------------------------ the run

def main():
    os.makedirs(SHOTS, exist_ok=True)
    me = machine_id()
    keys = Keys()
    out = keys.cmd('key', 'new', '--label', 'Проба')
    key = next(w for w in out.split() if w.startswith('RH-') and len(w) == 20)
    spare = keys.cmd('key', 'new', '--label', 'Второй')
    spare = next(w for w in spare.split() if w.startswith('RH-') and len(w) == 20)
    print(f'[keys] {key[-5:]}, {spare[-5:]}', flush=True)
    keys.start()
    pc = make_pc('pc')
    maps = []
    try:
        # 1. no key yet
        e = Ed(pc)
        l = answered(e)
        until(lambda: 'license:key' in e.rects(), 20)
        e.settle(5)
        scr, rs = on_screen(e)
        check(l.get('open') is False and l.get('why') == 'fresh', f'without a key access is closed ({l.get("why")})')
        others = sorted(k for k in rs if not k.startswith('license:'))
        check(scr == 'license' and 'license:key' in rs and not others, f'only the key screen is up (screen {scr}, also {others[:6]}, {sorted(rs)[:8]})')
        check(l.get('device') == me, 'the computer id is the hash of MachineGuid and the volume serial, as worked out here')
        check(refused(e, {'cmd': 'new_map', 'name': 'nope', 'size': 'small', 'ground': 'grass', 'time': 'day', 'dir': f'{W}/maps/nope', 'force': True}), 'a new map is refused')
        check(not os.path.exists(f'{W}/maps/nope'), 'and nothing is written for it')
        fit(e, 'key_screen')
        # 2. a typo, an unknown key
        typo = key[:-1] + ('2' if key[-1] != '2' else '3')
        e.type_key(typo)
        e.click('license:check')
        l = answered(e)
        check(l.get('why') == 'typed' and not l.get('open'), f'a typo is caught ({l.get("why")})')
        fit(e, 'key_typo')
        # well formed, never issued
        e.type_key('RH-22222-22222-2222' + core_sign('22222222222222'))
        e.click('license:check')
        l = answered(e)
        check(l.get('why') == 'unknown' and not l.get('open'), f'an unknown key is refused ({l.get("why")})')
        check(bool(l.get('text')), 'with a reason in words')
        fit(e, 'key_unknown')
        # 3. the right key
        e.type_key(key.lower().replace('-', ' '))
        e.click('license:check')
        l = until(lambda: (lambda l: l if l.get('open') else None)(e.lic()), 30) or e.lic()
        check(l.get('open') is True and l.get('key_tail') == key[-5:], 'the right key opens the editor')
        check(until(lambda: on_screen(e)[0] == 'start', 10), 'the start screen is back')
        f, err = new_map(e, 'licensed')
        check(bool(f) and os.path.exists(f), f'a new map is made ({err})')
        if f:
            maps.append(f)
            before = os.path.getmtime(f)
            time.sleep(1.1)
            r = e.try_call(cmd='save')
            check('error' not in r and os.path.getmtime(f) > before, f'and saved ({r.get("error")})')
        # about: the key and the change button
        e.call(cmd='app', op='about', show=True)
        rs = until(lambda: (lambda r: r if 'about:license' in r else None)(e.rects()), 10) or {}
        check('about:license' in rs and 'about:change_key' in rs, '«О программе» shows the key and «Сменить ключ»')
        fit(e, 'about')
        if 'about:change_key' in rs:
            e.click('about:change_key')
            check(until(lambda: 'license:change:win' in e.rects(), 10), '«Сменить ключ» opens its window')
            fit(e, 'change_key')
            e.type_key('RH-ABCDE', 'license:change:key')
            e.click('license:change:check')
            l = answered(e)
            check(l.get('change_why') == 'typed' and l.get('open'), 'a bad new key keeps the old one working')
            fit(e, 'change_key_reason')
            e.click('license:change:cancel')
        e.quit()
        stored = json.load(open(data_dir(pc) + '/license.json', encoding='utf-8'))
        check(me not in json.dumps({k: v for k, v in stored.items() if k != 'permit'}) and 'MachineGuid' not in json.dumps(stored),
              'the permit file keeps no machine data besides the signed hash')

        # 4. restart with the server down
        keys.stop()
        e = Ed(pc)
        time.sleep(2)
        l = e.lic()
        check(l.get('open') is True, 'a restart without the server still works')
        if maps:
            r = e.try_call(cmd='app', op='open', path=maps[0], force=True)
            check('error' not in r and until(lambda: e.call(cmd='status').get('loaded'), 120), f'and opens the map ({r.get("error")})')
        check(until(lambda: e.lic().get('renew_failed'), 30), 'the failed renewal is noted, quietly')
        e.quit()
        keys.start()

        # 5. the key on another computer
        keys.cmd('key', 'free', key)
        keys.cmd('key', 'bind', key, OTHER_PC)
        shutil.rmtree(data_dir(pc))
        os.makedirs(data_dir(pc))
        e = Ed(pc)
        e.type_key(key)
        e.click('license:check')
        l = answered(e)
        check(l.get('why') == 'devices' and not l.get('open'), f'a key already on another computer is refused ({l.get("why")})')
        check('другом компьютере' in (l.get('text') or ''), '«Этот ключ уже используется на другом компьютере»')
        fit(e, 'key_devices')
        check(me not in keys.devices(key), 'the server did not bind this computer')
        # freed by the owner: works here
        keys.cmd('key', 'free', key)
        e.click('license:check')
        l = until(lambda: (lambda l: l if l.get('open') else None)(e.lic()), 30) or {}
        check(l.get('open') is True, 'after «key free» the key works here')
        e.quit()

        # 6. a permit running out with a map open
        keys.stop()
        e = Ed(pc, prep=lambda: give_permit(keys, key, me, pc, 150))
        l = until(lambda: (lambda l: l if l.get('open') and l.get('renew_failed') else None)(e.lic()), 30) or {}
        check(l.get('open') is True, 'a short permit opens the editor while the server is away')
        f, err = new_map(e, 'lapse')
        check(bool(f), f'a map is opened ({err})')
        check(until(lambda: 'license:warn' in e.rects(), 10), 'the quiet note about the internet shows near the end')
        fit(e, 'warn')
        # `open` goes out the second the permit ends; the key screen takes over on the next frame
        l = until(lambda: (lambda l: l if not l.get('open') and l.get('why') else None)(e.lic()), 220) or {}
        check(l.get('lapsed') is True and l.get('why') == 'expired', f'the permit ran out with the map open ({l.get("why")}, lapsed {l.get("lapsed")})')
        st = e.call(cmd='status')
        check(bool(st.get('file')) and on_screen(e)[1].get('license:save'), 'the map stays open and «Сохранить карту» is offered')
        fit(e, 'lapsed')
        if f:
            before = os.path.getmtime(f)
            time.sleep(1.1)
            e.click('license:save')
            check(until(lambda: os.path.getmtime(f) > before, 20), 'the open map is saved from the key screen')
            check(not e.call(cmd='status').get('unsaved'), 'and nothing is left unsaved')
            # keys and clicks do not reach the map behind the key screen
            def mark_of(s):
                return (s.get('changed_entities'), s.get('changed_brushes'), (s.get('counts') or {}).get('point_entities'))
            rev = mark_of(e.call(cmd='status'))
            e.inp({'move': [640, 700]}, {'wait': 2}, {'click': 'left'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'},
                  {'key': 'Delete'}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, {'key': 'b'}, frames=6)
            st = e.call(cmd='status')
            check(not st.get('unsaved') and mark_of(st) == rev and st.get('license', {}).get('lapsed'), f'keys and clicks do not change the map ({rev} -> {mark_of(st)})')
        check(refused(e, {'cmd': 'new_map', 'name': 'more', 'size': 'small', 'ground': 'grass', 'time': 'day', 'dir': f'{W}/maps/more', 'force': True}), 'a new map is refused meanwhile')
        check(refused(e, {'cmd': 'save_as', 'path': f'{W}/maps/elsewhere.vmf'}) and not os.path.exists(f'{W}/maps/elsewhere.vmf'), 'and «save as» elsewhere too')
        keys.start()
        e.type_key(key)
        e.click('license:check')
        l = until(lambda: (lambda l: l if l.get('open') else None)(e.lic()), 30) or {}
        check(l.get('open') is True and bool(e.call(cmd='status').get('file')), 'the key checked again: work goes on with the same map')
        e.quit()

        # 6b. things falling when access ends: the fall is not written into the map
        keys.stop()
        vmf = drop_map()
        e = Ed(pc, [vmf], prep=lambda: give_permit(keys, key, me, pc, 90))
        loaded = until(lambda: (lambda s: s if s.get('loaded') and s.get('file') else None)(e.call(cmd='status')), 120)
        lic = e.lic()
        check(bool(loaded) and lic.get('open') is True, 'a map with a drum high up is open on a short permit')
        if loaded and lic.get('until'):
            # start the fall a moment before the permit ends; the copies are made while access holds
            while time.time() < lic['until'] - 1.5:
                time.sleep(0.1)
            r = e.try_call(cmd='drop', op='scatter', ids=[900], count=20, radius=60.0, seed=3)
            check(r.get('started') is True, f'the pile starts falling just before the end ({str(r)[:120]})')
            l = until(lambda: (lambda l: l if l.get('lapsed') else None)(e.lic()), 30) or {}
            falling = e.call(cmd='drop', op='status').get('active')
            check(l.get('lapsed') is True and falling is True, f'access ends while the pile still falls (falling: {falling})')
            last = until(lambda: (lambda s: s.get('last') if not s.get('active') and s.get('last') else None)(e.call(cmd='drop', op='status')), 60) or {}
            check('доступ' in str(last.get('error') or ''), f'the fall is refused, not written ({str(last.get("error"))[:80]})')
            t0 = os.path.getmtime(vmf)
            time.sleep(1.1)
            e.click('license:save')
            until(lambda: os.path.getmtime(vmf) > t0, 20)
            props = {i: o for i, o in vmf_origins(vmf).items() if i != 100}
            low = [i for i, o in props.items() if float(o.split()[2]) < 3000]
            check(len(props) > 1 and not low, f'the saved map has the drum and its {len(props) - 1} copies up where they were when access ended (fallen: {low[:5]})')
        e.quit()
        keys.start()

        # 7. revoked: the renewal at the next start takes access away (from a permit still valid, not the
        # short one 6b left behind)
        give_permit(keys, key, me, pc, 3600)
        keys.cmd('key', 'revoke', key)
        e = Ed(pc)
        l = until(lambda: (lambda l: l if not l.get('open') and l.get('why') else None)(e.lic()), 30) or {}
        check(l.get('why') == 'revoked', f'a revoked key closes the editor at the renewal ({l.get("why")})')
        check(refused(e, {'cmd': 'app', 'op': 'open', 'path': maps[0] if maps else 'x.vmf', 'force': True}), 'and a map does not open')
        fit(e, 'key_revoked')
        e.quit()

        # 8. another computer's program and data folders copied here
        keys.cmd('key', 'free', spare)
        keys.cmd('key', 'bind', spare, OTHER_PC)
        other = make_pc('pc_copy')
        shutil.rmtree(other)
        shutil.copytree(pc, other)
        permit = json.loads(keys.cmd('key', 'permit', spare, OTHER_PC))
        json.dump(permit, open(data_dir(other) + '/license.json', 'w', encoding='utf-8'))
        e = Ed(other)
        l = answered(e)
        check(not l.get('open') and l.get('why') == 'otherdevice', f'a copied program and data folder opens nothing here ({l.get("why")})')
        check(refused(e, {'cmd': 'app', 'op': 'open', 'path': maps[0] if maps else 'x.vmf', 'force': True}), 'a map does not open from the copy')
        fit(e, 'copied')
        e.click('license:check')
        l = answered(e)
        check(not l.get('open') and l.get('why') == 'devices', 'and its key is refused for this computer')
        e.quit()

        # 9. the clock turned back
        keys.cmd('key', 'free', spare)
        shutil.rmtree(data_dir(pc))
        os.makedirs(data_dir(pc))
        e = Ed(pc)
        e.type_key(spare)
        e.click('license:check')
        check(until(lambda: e.lic().get('open'), 30), 'the second key works here')
        e.quit()
        p = data_dir(pc) + '/license.json'
        st = json.load(open(p, encoding='utf-8'))
        st['seen'] = int(time.time()) + 3 * 86400
        json.dump(st, open(p, 'w', encoding='utf-8'))
        e = Ed(pc)
        l = answered(e)
        check(not l.get('open') and l.get('why') == 'clockback', f'a clock behind what was seen closes the editor ({l.get("why")})')
        fit(e, 'clock')
        e.quit()

        # 10. a map named on the command line waits for the key
        if maps:
            shutil.rmtree(data_dir(pc))
            os.makedirs(data_dir(pc))
            keys.cmd('key', 'free', spare)
            e = Ed(pc, [maps[0]])
            time.sleep(3)
            st = e.call(cmd='status')
            check(not st.get('file'), f'a map on the command line does not open without a key ({st.get("file")})')
            e.type_key(spare)
            e.click('license:check')
            check(until(lambda: os.path.basename(e.call(cmd='status').get('file') or '') == os.path.basename(maps[0]), 120), 'and opens once the key is checked')
            e.quit()

        # 11. a shared-editing room run without a window closes, with the map saved, when the permit ends
        keys.stop()
        serve_map = drop_map()
        permit = json.loads(keys.cmd('key', 'permit', spare, me, '45'))
        json.dump(permit, open(data_dir(pc) + '/license.json', 'w', encoding='utf-8'))
        env = dict(os.environ)
        env.pop('WF_DATA_DIR', None)
        env.update({'LOCALAPPDATA': pc + '/lad', 'WF_BACKUP_DIR': pc + '/backups'})
        err = f'{pc}/serve.err'
        t0 = os.path.getmtime(serve_map)
        sp = subprocess.Popen([pc + '/program/rusty-hammer.exe', '--serve', serve_map, '--port', str(free(range(42460, 42480))), '--bind', '127.0.0.1',
                               '--code', 'KQ7M3X', '--autosave', '600'], env=env, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                              stderr=open(err, 'w', encoding='utf-8'), creationflags=0x4000)
        try:
            up = until(lambda: 'слушаю' in open(err, encoding='utf-8', errors='replace').read() or sp.poll() is not None, 60)
            check(bool(up) and sp.poll() is None, 'a room starts on a valid permit')
            code = None
            try:
                code = sp.wait(120)
            except subprocess.TimeoutExpired:
                pass
            text = open(err, encoding='utf-8', errors='replace').read()
            check(code is not None and 'доступ к редактору закончился' in text, f'when the permit ends the room closes by itself (exit {code})')
            check(code == 0 and 'не сохранена' not in text, f'and its map is saved as it closes (file rewritten: {os.path.getmtime(serve_map) > t0})')
        finally:
            if sp.poll() is None:
                sp.kill()
                sp.wait(30)
        sp2 = subprocess.run([pc + '/program/rusty-hammer.exe', '--serve', serve_map, '--port', '42479', '--bind', '127.0.0.1'], env=env,
                             stdin=subprocess.DEVNULL, capture_output=True, timeout=60)
        check(sp2.returncode != 0 and 'нет доступа' in sp2.stderr.decode('utf-8', 'replace'), 'and a new room does not start once it has ended')
    finally:
        keys.stop()
    print('FAILS:', len(FAILS))
    for f in FAILS:
        print('  -', f)
    json.dump(FIT, open(f'{SHOTS}/{TAG}_fit.json', 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
    return 1 if FAILS else 0


ALPHA = '23456789ABCDEFGHJKLMNPQRSTUVWXYZ'


def core_sign(body):
    return ALPHA[sum(ALPHA.index(c) * (2 * i + 1) for i, c in enumerate(body)) % 32]


if __name__ == '__main__':
    sys.exit(main())
