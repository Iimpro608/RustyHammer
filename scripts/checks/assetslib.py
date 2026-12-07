"""Sandbox runs for the «Ресурсы проекта» checks: a renamed exe copy on a free port of 27980–27999, every data path
under scratchpad/sbassets, a small test map with its own project, driven through the control port and real input
events, stopped by its own PID."""
import glob, json, os, re, shutil, socket, struct, subprocess, sys, time, zlib

import ownport

# python -I ignores PYTHONIOENCODING; the checks print Russian names
sys.stdout.reconfigure(encoding='utf-8', errors='replace')
sys.stderr.reconfigure(encoding='utf-8', errors='replace')

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
W = os.environ.get('RH_ASSETS_SB') or SB + '/sbassets'
SHOTS = W + '/shots'
MAPS = W + '/maps'
FILES = W + '/files'
BUILT = os.environ.get('WF_EXE') or SB + '/assetstarget/release/rusty-hammer.exe'
EXE = W + '/bin/wfassets.exe'
PORTS = range(27980, 28000)
# the layout a check runs in (RH_LAYOUT=full: «Полный») and the larger interface scales it also tries
SIMPLE = os.environ.get('RH_LAYOUT', '').lower() != 'full'
LAYOUT = 'Простой' if SIMPLE else 'Полный'
SCALES = (1.25,)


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
    raise RuntimeError('no free port in 27980-27999')


def log_text():
    out = ''
    for f in glob.glob(W + '/lad/**/rusty-hammer.log', recursive=True):
        out += open(f, encoding='utf-8', errors='replace').read()
    return out


# ------------------------------------------------------------------------------------------ test files

def png(path, w, h, pixel):
    """A plain RGB(A) PNG written by hand: pixel(x, y) -> (r, g, b) or (r, g, b, a)."""
    first = pixel(0, 0)
    alpha = len(first) == 4
    rows = []
    for y in range(h):
        row = bytearray([0])
        for x in range(w):
            row.extend(pixel(x, y))
        rows.append(bytes(row))
    raw = zlib.compress(b''.join(rows), 6)

    def chunk(t, d):
        return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)

    hdr = struct.pack('>IIBBBBB', w, h, 8, 6 if alpha else 2, 0, 0, 0)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, 'wb').write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', hdr) + chunk(b'IDAT', raw) + chunk(b'IEND', b''))
    return path


def brick(x, y):
    row = y // 24
    off = 24 if row % 2 else 0
    mortar = y % 24 < 3 or (x + off) % 48 < 3
    return (200, 196, 186) if mortar else (150 + (x * 7 + y * 3) % 30, 62 + (x + y) % 15, 40)


def grass(x, y):
    return (40 + (x * 13 + y * 7) % 40, 110 + (x * 5 + y * 11) % 60, 30)


def dirt(x, y):
    return (110 + (x * 3 + y * 17) % 30, 80 + (x * 11 + y) % 20, 50)


def box(x1, y1, z1, x2, y2, z2, mat, sid):
    planes = [
        ((x1, y2, z2), (x2, y2, z2), (x2, y1, z2), '[1 0 0 0] 0.25', '[0 -1 0 0] 0.25'),
        ((x1, y1, z1), (x2, y1, z1), (x2, y2, z1), '[1 0 0 0] 0.25', '[0 -1 0 0] 0.25'),
        ((x1, y2, z2), (x1, y1, z2), (x1, y1, z1), '[0 1 0 0] 0.25', '[0 0 -1 0] 0.25'),
        ((x2, y2, z1), (x2, y1, z1), (x2, y1, z2), '[0 1 0 0] 0.25', '[0 0 -1 0] 0.25'),
        ((x2, y2, z2), (x1, y2, z2), (x1, y2, z1), '[1 0 0 0] 0.25', '[0 0 -1 0] 0.25'),
        ((x2, y1, z1), (x1, y1, z1), (x1, y1, z2), '[1 0 0 0] 0.25', '[0 0 -1 0] 0.25'),
    ]
    out = [f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n']
    for k, (a, b, c, u, v) in enumerate(planes):
        p = ' '.join(f'({q[0]} {q[1]} {q[2]})' for q in (a, b, c))
        out.append(f'\t\tside\n\t\t{{\n\t\t\t"id" "{sid * 10 + k}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "{mat}"\n'
                   f'\t\t\t"uaxis" "{u}"\n\t\t\t"vaxis" "{v}"\n\t\t\t"rotation" "0"\n\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}}\n')
    out.append('\t}\n')
    return ''.join(out)


WALL = 'BRICK/BRICKWALL001A'


def only_kit(ed, name, models):
    """The one set `name` with these models: sets left by other checks go, so «Строить из набора» opens this one."""
    for k in list(ed.call(cmd='kit') or {}):
        ed.call(cmd='kit', name=k, delete=True)
    ed.call(cmd='kit', name=name, add=models)


def build_strip(ed, name='Стены', models=None):
    """Pieces snap only while the «Набор» strip is open: open it the way a hand does, from the catalogue."""
    only_kit(ed, name, models or [WALLM])
    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    ed.click('quick:bar', frames=6)
    ed.wait_rect('kit:bar')


def close_strip(ed):
    ed.click('kit:bar:close', frames=6)


def make_map(name='rhtest', extra='', roof=True):
    """A closed room 512×512×256 with a spawn and a light, and its own project file beside it. `extra` is more VMF
    entity text."""
    d = f'{MAPS}/{name}'
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    t = 16
    solids = [
        box(-t, -t, -t, 512 + t, 512 + t, 0, WALL, 2),
        box(-t, -t, 0, 0, 512 + t, 256, WALL, 4),
        box(512, -t, 0, 512 + t, 512 + t, 256, WALL, 5),
        box(0, -t, 0, 512, 0, 256, WALL, 6),
        box(0, 512, 0, 512, 512 + t, 256, WALL, 7),
    ]
    if roof:
        solids.insert(1, box(-t, -t, 256, 512 + t, 512 + t, 256 + t, WALL, 3))
    vmf = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
           'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n'
           + ''.join(solids) + '}\n'
           'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "256 256 8"\n}\n'
           'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 240 220 400"\n\t"origin" "256 256 200"\n}\n' + extra)
    open(f'{d}/{name}.vmf', 'w', newline='\r\n').write(vmf)
    json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{d}/{name}.rhproj', 'w'), indent=1)
    return f'{d}/{name}.vmf'


def wav(path, rate, seconds=0.3, bits=16):
    n = int(rate * seconds)
    import math
    if bits == 16:
        data = b''.join(struct.pack('<h', int(9000 * math.sin(k * 2 * math.pi * 440 / rate))) for k in range(n))
    else:
        data = bytes(128 + int(60 * math.sin(k * 2 * math.pi * 440 / rate)) for k in range(n))
    ba = bits // 8
    fmt = struct.pack('<HHIIHH', 1, 1, rate, rate * ba, ba, bits)
    body = b'WAVE' + b'fmt ' + struct.pack('<I', len(fmt)) + fmt + b'data' + struct.pack('<I', len(data)) + data
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, 'wb').write(b'RIFF' + struct.pack('<I', len(body)) + body)
    return path


def model_copy(src, dst_dir, stem, internal, cdmat, parts=('mdl', 'vvd', 'dx90.vtx', 'dx80.vtx', 'sw.vtx', 'phy')):
    """An HL2 model copied out of the VPK under a new internal path (`internal`, like 'rhkit/cleat.mdl') and a new
    material folder (`cdmat`, like 'models\\rhkit/')."""
    os.makedirs(dst_dir, exist_ok=True)
    out = {}
    for ext in parts:
        b = bytearray(hl2_file(f'{src}.{ext}'))
        if ext == 'mdl':
            b[12:76] = internal.encode().ljust(64, b'\0')
            nc, ci = struct.unpack_from('<ii', b, 212)
            for k in range(nc):
                o = struct.unpack_from('<i', b, ci + k * 4)[0]
                old = b.index(b'\0', o) - o
                assert len(cdmat) <= old, 'material folder must not grow'
                b[o:o + old] = cdmat.encode().ljust(old, b'\0')
        p = f'{dst_dir}/{stem}.{ext}'
        open(p, 'wb').write(b)
        out[ext] = p
    return out


# ------------------------------------------------------------------------------------------ the editor

class Ed:
    def __init__(self, tag, args=(), extra_env=None, scale=None, size=None):
        self.tag = tag
        s = {}
        p = W + '/settings.json'
        if os.path.exists(p):
            s = json.load(open(p, encoding='utf-8'))
        s['ui_scale'] = scale or 1.0
        s['tour_done'] = True
        s['simple'] = SIMPLE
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

    def view(self):
        return self.call(cmd='ui')['view_rect']

    def rects(self):
        return (self.call(cmd='ui') or {}).get('rects') or {}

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

    def click_at(self, x, y, frames=4, button='left'):
        self.inp({'move': [x, y]}, {'wait': 2}, {'click': button}, frames=frames)

    def click(self, name, frames=4, button='left'):
        r = self.scrolled_to(name, self.wait_rect(name))
        self.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames, button)

    def scrolled_to(self, name, r):
        """The «Оптимизация» panel and the «Игровые объекты» list are scrolls: a button can lie below the fold,
        where the mark still is but a click lands on nothing. Wheels the panel until the button is inside it and
        has stopped."""
        for _ in range(60):
            box = self.rect('thing:panel' if name.startswith('thing:') else 'opt:tools')
            if box is None or not box[0] <= (r[0] + r[2]) / 2 <= box[2]:
                return r
            if r[1] >= box[1] and r[3] <= box[3]:
                self.settle(8)
                again = self.rect(name)
                if again == r:
                    return r
                r = again or r
                continue
            self.inp({'move': [(box[0] + box[2]) / 2, (box[1] + box[3]) / 2]}, {'wheel': 2 if r[1] < box[1] else -2}, frames=4)
            r = self.rect(name) or r
        return r

    def key(self, k, frames=4):
        self.inp({'key': k}, frames=frames)

    def ctrl(self, k, frames=8):
        """Ctrl held while a key is pressed, as a hand does it."""
        self.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=frames)

    def unsaved(self):
        return self.call(cmd='status').get('unsaved')

    def drop(self, *paths):
        """Files dragged from Explorer and let go over the middle of the window."""
        steps = [{'move': [700, 400]}]
        for p in paths:
            steps.append({'drag_file': p})
        for p in paths:
            steps.append({'drop': p})
        self.inp(*steps, frames=6)

    def assets(self, **kw):
        return self.call(cmd='assets', **kw)

    def wait_loaded(self, timeout=300):
        t0 = time.time()
        while time.time() - t0 < timeout:
            ok, s = self.try_call(cmd='status')
            if ok and s.get('loaded', s.get('ready')):
                ok2, a = self.try_call(cmd='app', op='state')
                if not ok2 or not a.get('start_screen'):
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


# ------------------------------------------------------------------------------------------ game files, read only

HL2 = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/sourceengine'


class Vpk:
    """A VPK directory (v1/v2), read only: path -> bytes."""

    def __init__(self, dir_path):
        self.dir = dir_path
        b = open(dir_path, 'rb').read()
        sig, ver, tree = struct.unpack_from('<III', b, 0)
        assert sig == 0x55AA1234, dir_path
        at = 12 if ver == 1 else 28
        self.data_start = at + tree
        self.raw = b
        self.files = {}
        p = at

        def cs():
            nonlocal p
            e = b.index(b'\0', p)
            s = b[p:e].decode('latin1')
            p = e + 1
            return s

        while True:
            ext = cs()
            if not ext:
                break
            while True:
                d = cs()
                if not d:
                    break
                while True:
                    n = cs()
                    if not n:
                        break
                    crc, pre, arc, ofs, ln, term = struct.unpack_from('<IHHIIH', b, p)
                    p += 18
                    small = b[p:p + pre]
                    p += pre
                    path = (n + '.' + ext) if d == ' ' else (d + '/' + n + '.' + ext)
                    self.files[path.lower()] = (arc, ofs, ln, small)

    def read(self, path):
        arc, ofs, ln, small = self.files[path.lower()]
        if arc == 0x7fff:
            body = self.raw[self.data_start + ofs:self.data_start + ofs + ln]
        else:
            f = open(self.dir.replace('_dir.vpk', f'_{arc:03d}.vpk'), 'rb')
            f.seek(ofs)
            body = f.read(ln)
        return small + body


def hl2_file(path):
    for n in ('hl2_misc', 'hl2_textures', 'hl2_sound_misc'):
        v = Vpk(f'{HL2}/{n}_dir.vpk')
        if path.lower() in v.files:
            return v.read(path)
    raise KeyError(path)


# ------------------------------------------------------------------------------------------ kit pieces

WALLM = 'models/props_debris/concrete_section128wall002a.mdl'
ents = (f'entity\n{{\n\t"id" "300"\n\t"classname" "prop_static"\n\t"model" "{WALLM}"\n\t"origin" "256 128 64"\n\t"angles" "0 0 0"\n}}\n'
        f'entity\n{{\n\t"id" "301"\n\t"classname" "prop_static"\n\t"model" "{WALLM}"\n\t"origin" "120 400 64"\n\t"angles" "0 0 0"\n}}\n')


def ent(ed, i):
    return [e for e in ed.call(cmd='list', model=WALLM)['entities'] if e['id'] == i][0]


def mapping(ed):
    """Window point of a ground point at the pieces' pivot height, from two pivots and where their handles show."""
    pts = []
    for i in (300, 301):
        ed.call(cmd='select', ids=[i])
        ed.settle(4)
        h = ed.call(cmd='ui')['handles']
        pts.append((h['pivot'], h['centre'], h['tips'][0]))
    (w0, s0, tip), (w1, s1, _) = pts
    wa, wb = complex(w0[0], w0[1]), complex(w1[0], w1[1])
    sa, sb = complex(s0[0], s0[1]), complex(s1[0], s1[1])
    # the screen's y runs down: the view can be a mirror image of the ground, which two points cannot tell;
    # the X arrow says which way +X goes
    plain = (sb - sa) / (wb - wa)
    mirror = (sb - sa) / (wb - wa).conjugate()
    want = complex(tip[0], tip[1]) - sa
    flip = abs(mirror / abs(mirror) - want / abs(want)) < abs(plain / abs(plain) - want / abs(want))

    def to_screen(x, y):
        d = complex(x, y) - wa
        z = sa + (mirror * d.conjugate() if flip else plain * d)
        return [z.real, z.imag]
    return to_screen


# ------------------------------------------------------------------------------------------ BSP

def bsp_lump(data, i):
    ofs, ln, _v, _cc = struct.unpack_from('<iiii', data, 8 + i * 16)
    return data[ofs:ofs + ln]


def bsp_pak_names(path):
    import io, zipfile
    data = open(path, 'rb').read()
    z = zipfile.ZipFile(io.BytesIO(bsp_lump(data, 40)))
    return {n.lower(): z.read(n) for n in z.namelist()}


def bsp_texdata_names(path):
    """Material names the compiled faces use (texdata string table)."""
    data = open(path, 'rb').read()
    table = bsp_lump(data, 44)
    strings = bsp_lump(data, 43)
    out = set()
    for k in range(len(table) // 4):
        o = struct.unpack_from('<i', table, k * 4)[0]
        end = strings.index(b'\0', o)
        out.add(strings[o:end].decode('latin1').lower())
    return out


def bsp_static_props(path):
    """Model names of the static prop lump (game lump 'sprp')."""
    data = open(path, 'rb').read()
    gl = bsp_lump(data, 35)
    n = struct.unpack_from('<i', gl, 0)[0]
    for k in range(n):
        gid, flags, ver, ofs, ln = struct.unpack_from('<iHHii', gl, 4 + k * 16)
        if gid == 0x73707270:
            sp = data[ofs:ofs + ln]
            cnt = struct.unpack_from('<i', sp, 0)[0]
            return [sp[4 + i * 128:4 + i * 128 + 128].split(b'\0')[0].decode('latin1').lower() for i in range(cnt)]
    return []


def bsp_static_prop_records(path):
    """Static prop game lump ('sprp'): (version, stride, records), where each record has
    'model', 'origin' and 'scale' (final float of each 80-byte record when version == 11)."""
    data = open(path, 'rb').read()
    gl = bsp_lump(data, 35)
    n = struct.unpack_from('<i', gl, 0)[0]
    for k in range(n):
        gid, flags, ver, ofs, ln = struct.unpack_from('<iHHii', gl, 4 + k * 16)
        if gid == 0x73707270:
            sp = data[ofs:ofs + ln]
            nd = struct.unpack_from('<i', sp, 0)[0]
            names = [sp[4 + i * 128:4 + i * 128 + 128].split(b'\0')[0].decode('latin1').lower().replace('\\', '/') for i in range(nd)]
            p = 4 + nd * 128
            nl = struct.unpack_from('<i', sp, p)[0]
            p += 4 + nl * 2
            cnt = struct.unpack_from('<i', sp, p)[0]
            p += 4
            stride = (len(sp) - p) // cnt if cnt > 0 else 0
            recs = []
            for i in range(cnt):
                rec = p + i * stride
                origin = struct.unpack_from('<3f', sp, rec)
                midx = struct.unpack_from('<H', sp, rec + 24)[0]
                model = names[midx] if midx < len(names) else ''
                sc = struct.unpack_from('<f', sp, rec + 76)[0] if (ver == 11 and stride == 80) else None
                recs.append({'model': model, 'origin': origin, 'scale': sc})
            return ver, stride, recs
    return None, 0, []


# ------------------------------------------------------------------ prefab and placing helpers

def ents_of(text):
    out = []
    for m in re.finditer(r'^entity\r?\n\{\r?\n(.*?)^\}\r?\n', text, re.S | re.M):
        body = m.group(0)
        keys = {}
        depth = 0
        for line in body.splitlines()[2:]:
            s = line.strip()
            if s == '{':
                depth += 1
            elif s == '}':
                depth -= 1
            elif depth == 0:
                kv = re.match(r'^"([^"]*)" "([^"]*)"$', s)
                if kv:
                    keys.setdefault(kv.group(1), kv.group(2))
        pts = [tuple(float(v) for v in p.split()) for p in re.findall(r'\(([-\d.e ]+)\)', ''.join(re.findall(r'"plane" "([^"]+)"', body)))]
        bb = None
        if pts:
            bb = ([min(p[k] for p in pts) for k in range(3)], [max(p[k] for p in pts) for k in range(3)])
        cm = re.search(r'connections\r?\n\t\{\r?\n(.*?)\t\}', body, re.S)
        conn = re.findall(r'"([^"]+)" "([^"]+)"', cm.group(1)) if cm else []
        mats = re.findall(r'"material" "([^"]+)"', body)
        sid = [int(x) for x in re.findall(r'solid\r?\n\t\{\r?\n\t\t"id" "(\d+)"', body)]
        out.append({'class': keys.get('classname', ''), 'keys': keys, 'box': bb, 'conn': conn, 'body': body, 'mats': mats, 'solids': sid})
    return out


def of(E, c):
    return [e for e in E if e['class'] == c]


def mid(bb):
    return [(bb[0][k] + bb[1][k]) / 2 for k in range(3)]


def size(bb):
    return [bb[1][k] - bb[0][k] for k in range(3)]


def wait(pred, what, timeout=30):
    t0 = time.time()
    while time.time() - t0 < timeout:
        if pred():
            return True
        time.sleep(0.2)
    check(False, f'timed out: {what}')
    return False


def floor_map(ed):
    """Window point of a floor point, from where the «Броня» ghost lands under two pointer positions."""
    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    ed.click('cat:game', frames=6)
    ed.click('thing:kind:armor', frames=4)
    v = ed.view()
    cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2

    def ghost_at(x, y):
        ed.inp({'move': [x, y]}, frames=4)
        return (ed.call(cmd='ui').get('thing') or {}).get('ghost')
    # two pointer spots where the ghost lies on the floor itself, not on the light or a block
    good = []
    for dx, dy in ((-60, -60), (100, 50), (-120, 60), (140, -80), (40, 120), (-160, -120), (200, 100)):
        g = ghost_at(cx + dx, cy + dy)
        if g and abs(g[2]) < 1:
            good.append((cx + dx, cy + dy, g))
    good.sort(key=lambda s: s[0])
    check(len(good) >= 2, f'the ghost lies on the floor where it is measured: {len(good)}')
    (x0, y0, g0), (x1, y1, g1) = good[0], good[-1]
    kx, ky = (g1[0] - g0[0]) / (x1 - x0), (g1[1] - g0[1]) / (y1 - y0)
    ed.key('Escape', frames=3)
    ed.key('Escape', frames=3)
    return lambda x, y: [x0 + (x - g0[0]) / kx, y0 + (y - g0[1]) / ky]


def hold_and_put(ed, screen, slug, x, y, turns):
    ed.click('seg:Вещи', frames=4)
    ed.click('seg:Каталог', frames=6)
    ed.click('cat:prefabs', frames=6)
    ed.click(f'prefab:item:{slug}', frames=4)
    ed.inp({'move': screen(x, y)}, frames=6)
    for _ in range(turns):
        ed.key('r', frames=3)
    rep = ed.call(cmd='ui').get('prefab') or {}
    ed.inp({'click': 'left'}, frames=10)
    return rep


def png_lines(p):
    """Unfiltered rows of an 8-bit RGB or RGBA PNG: (width, bytes per pixel, rows)."""
    import zlib
    data = open(p, 'rb').read()
    w, h = struct.unpack_from('>II', data, 16)
    bpp = 4 if data[25] == 6 else 3
    idat, i = b'', 8
    while i < len(data):
        ln, typ = struct.unpack_from('>I4s', data, i)
        if typ == b'IDAT':
            idat += data[i + 8:i + 8 + ln]
        i += 12 + ln
    raw, stride = zlib.decompress(idat), w * bpp
    out, prev, o = [], bytearray(stride), 0
    for _ in range(h):
        f = raw[o]
        line = bytearray(raw[o + 1:o + 1 + stride])
        o += 1 + stride
        for x in range(stride):
            a = line[x - bpp] if x >= bpp else 0
            b = prev[x]
            c = prev[x - bpp] if x >= bpp else 0
            if f == 1: line[x] = (line[x] + a) & 255
            elif f == 2: line[x] = (line[x] + b) & 255
            elif f == 3: line[x] = (line[x] + (a + b) // 2) & 255
            elif f == 4:
                pp = a + b - c
                pa, pb, pc = abs(pp - a), abs(pp - b), abs(pp - c)
                line[x] = (line[x] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        out.append(line)
        prev = line
    return w, bpp, out


def png_rows(p):
    """Luminance rows of an editor frame (8-bit RGB or RGBA PNG)."""
    w, bpp, lines = png_lines(p)
    return [[l[x * bpp] * 0.3 + l[x * bpp + 1] * 0.59 + l[x * bpp + 2] * 0.11 for x in range(w)] for l in lines]


def mean_rgb(p, box, step=3):
    """Mean colour of a box of a frame."""
    w, bpp, lines = png_lines(p)
    x0, y0, x1, y1 = [int(v) for v in box]
    s, n = [0, 0, 0], 0
    for y in range(y0, y1, step):
        for x in range(x0, x1, step):
            for k in range(3):
                s[k] += lines[y][x * bpp + k]
            n += 1
    return [v / max(n, 1) for v in s]