"""The «Растения» brush, driven through the window's input at display scale 1.0 and 1.5.

Per scale, in a fresh sandbox with its own free control port (confirmed in the editor's log):
  Alt+click a thing on the map takes its model; a ready-made set and the density steps fill the brush;
  the wheel sizes it; a stroke lays things on open ground with the spacing kept; Shift erases only the
  brush's models, «стирать любые вещи» erases any; Ctrl+Z per stroke gives the map back byte for byte;
  a stroke saved with Ctrl+S replays through owner_edits onto the generator output, and the replayed
  piece compiles with vbsp++ with the new prop_static in its static prop lump.

usage: python foliage_brush.py [--scale 1.0,1.5] [--no-cut] [--exe <built exe>]"""
import json, math, os, re, shutil, socket, struct, subprocess, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import sb8lib
from sb8lib import check, FAILS

SB = sb8lib.SB
ROOT = SB + '/fol'
GEN_VMF = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/rp_widowsfield_a1.vmf'
GEN = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen'
TOOLS = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer/tools'
VBSP = 'C:/Users/user/Desktop/gmod-server/tools/map-editor/toolsplusplus/tools++_windows/vbsp++.exe'
GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod'
sys.path[:0] = [GEN, TOOLS]


def arg(name, default):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


SCALES = [float(s) for s in arg('--scale', '1.0,1.5').split(',')]
BUILT = arg('--exe', SB + '/lighttarget/release/rusty-hammer.exe')
CUT = '--no-cut' not in sys.argv


def free_port():
    with socket.socket() as s:
        s.bind(('127.0.0.1', 0))
        return s.getsockname()[1]


def ents(text):
    """id -> (classname, model, origin, raw) of every point entity."""
    out = {}
    for m in re.finditer(r'\nentity\n\{\n(.*?)\n\}(?=\n)', text, re.S):
        raw = m.group(0)
        kv = dict(re.findall(r'^\t"([^"]+)" "([^"]*)"$', m.group(1), re.M))
        if 'origin' in kv:
            out[kv.get('id')] = (kv.get('classname', ''), (kv.get('model') or '').lower().replace('\\', '/'), tuple(map(float, kv['origin'].split())), raw)
    return out


def norm(m):
    return m.lower().replace('\\', '/')


class Sand:
    def __init__(self, scale, tag='', extra=None):
        self.scale = scale
        self.W = f'{ROOT}/s{int(scale * 100)}{tag}'
        if os.path.exists(self.W):
            shutil.rmtree(self.W)
        for d in ('base', 'edit', 'bin', 'shots', 'lad'):
            os.makedirs(f'{self.W}/{d}')
        shutil.copyfile(GEN_VMF, self.W + '/base/rp_widowsfield_a1.gen.vmf')
        env = dict(os.environ, WF_EDIT_DIR=self.W + '/edit', WF_OUT_DIR=self.W + '/out', WF_OWNER_EDITS=self.W + '/owner_edits.json', WF_EDIT_BASE=self.W + '/base', PYTHONIOENCODING='utf-8')
        r = subprocess.run([sys.executable, TOOLS + '/edits.py', 'open', '--no-launch'], capture_output=True, text=True, encoding='utf-8', env=env)
        check(r.returncode == 0 and os.path.exists(self.W + '/edit/rp_widowsfield_a1.vmf'), f'[{scale}] working copy opened by edits.py: {(r.stdout + r.stderr).strip()[-200:]}')
        sb8lib.W, sb8lib.SHOTS = self.W, self.W + '/shots'
        sb8lib.EXE = self.W + '/bin/rhfol.exe'
        shutil.copy2(BUILT, sb8lib.EXE)
        self.port = sb8lib.PORT = free_port()
        self.e = sb8lib.Ed('fol', extra_env={'WF_SCALE': str(scale), **(extra or {})})
        self.e.wait_loaded()
        log = open(f'{self.W}/fol.err', encoding='utf-8', errors='replace').read()
        check(f'порт управления 127.0.0.1:{self.port}' in log, f'[{scale}] editor of this run answers on its own port {self.port} (pid {self.e.proc.pid})')
        self.e.key('Escape', frames=6)
        self.n = 0

    def st(self):
        return self.e.call(cmd='status')

    def fol(self):
        return self.st()['foliage']

    def snap(self, name):
        p = f'{self.W}/{name}.vmf'
        if os.path.exists(p):
            os.remove(p)
        self.e.call(cmd='save', path=p)
        return open(p, 'rb').read()

    def shot(self, name):
        p = self.e.shot(name)
        print('  shot', p)
        return p

    def view(self):
        v = self.e.ui().get('view_rect')
        return v

    def cam(self, pos, ang):
        self.e.call(cmd='camera', pos=pos, ang=ang)
        self.e.settle(8)

    def stroke(self, a, b, mods=(), frames=24, shot=None):
        steps = [{'key_down': k} for k in mods] + [{'move': a}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': b, 'frames': frames}}, {'wait': 3}]
        self.e.inp(*steps, frames=4)
        p = self.shot(shot) if shot else None
        self.e.inp({'release': 'left'}, *[{'key_up': k} for k in mods], frames=4)
        return p

    def stop(self):
        self.e.stop()


def find_spot(e, base):
    """Open ground with trees around: an empty 1500-unit square inside a well-planted 3500-unit one, flat, under the sky."""
    import collections
    cell = 500
    g = collections.Counter((int(v[2][0] // cell), int(v[2][1] // cell)) for v in base.values() if v[0] == 'prop_static')
    xs = [k[0] for k in g]
    ys = [k[1] for k in g]
    cands = []
    for x in range(min(xs), max(xs)):
        for y in range(min(ys), max(ys)):
            inner = sum(g[(x + i, y + j)] for i in (-1, 0, 1) for j in (-1, 0, 1))
            ring = sum(g[(x + i, y + j)] for i in range(-3, 4) for j in range(-3, 4))
            if inner <= 1 and ring >= 25:
                cands.append((-ring, (x + 0.5) * cell, (y + 0.5) * cell))
    for _, x, y in sorted(cands):
        h = e.call(cmd='raycast', **{'from': [x, y, 9000]}, dir=[0, 0, -1])
        if not h.get('hit') or h.get('entity') or h['normal'][2] < 0.93:
            continue
        z = h['point'][2]
        up = e.call(cmd='raycast', **{'from': [x, y, z + 8]}, dir=[0, 0, 1])
        if up.get('hit') and up['distance'] < 4000:
            continue
        return [x, y, z]
    raise RuntimeError('no open ground found')


def water_spot(text):
    """The middle of the widest water brush top: (x, y, z)."""
    best = None
    for m in re.finditer(r'\n\tsolid\n\t\{\n.*?\n\t\}(?=\n)', text, re.S):
        body = m.group(0)
        if not re.search(r'"material" "[^"]*water[^"]*"', body, re.I):
            continue
        pts = [tuple(map(float, q.split())) for q in re.findall(r'\(([^)]*)\)', ' '.join(re.findall(r'"plane" "([^"]*)"', body)))]
        lo = [min(q[k] for q in pts) for k in range(3)]
        hi = [max(q[k] for q in pts) for k in range(3)]
        area = (hi[0] - lo[0]) * (hi[1] - lo[1])
        if best is None or area > best[0]:
            best = (area, [(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2, hi[2]])
    return best[1] if best else None


def spacing_ok(pts, d):
    worst = min((math.dist(p[:2], q[:2]) for i, p in enumerate(pts) for q in pts[i + 1:]), default=1e9)
    return worst >= d - 0.6, worst


def bsp_static_props(path):
    b = open(path, 'rb').read()
    ofs, ln = struct.unpack_from('<ii', b, 8 + 35 * 16)
    n = struct.unpack_from('<i', b, ofs)[0]
    for k in range(n):
        gid, flags, ver, fo, fl = struct.unpack_from('<iHHii', b, ofs + 4 + k * 16)
        if gid == 0x73707270:   # 'sprp'
            p = fo
            nd = struct.unpack_from('<i', b, p)[0]
            names = [b[p + 4 + i * 128:p + 4 + (i + 1) * 128].split(b'\0')[0].decode() for i in range(nd)]
            p += 4 + nd * 128
            nl = struct.unpack_from('<i', b, p)[0]
            p += 4 + nl * 2
            return struct.unpack_from('<i', b, p)[0], names
    return 0, []


def run(scale):
    s = Sand(scale)
    e = s.e
    try:
        f = s.fol()
        presets = {p['key']: p for p in f['presets']}
        print(f'[{scale}] presets:', {k: len(p['models']) for k, p in presets.items()})
        check(all(presets[k]['models'] for k in ('forest', 'edge', 'bushes', 'rocks', 'wet')), f'[{scale}] every ready-made set has models from this map')
        bad = [m for p in presets.values() for m in p['models'] if re.search(r'gun|rifle|pistol|car|truck|computer|monitor|phone|radio|lamp|pole|wire', m.rsplit('/', 1)[-1])]
        check(not bad, f'[{scale}] no firearms or modern things in the sets {bad[:3]}')

        # the tool from the group strip
        if not e.rect('tool:Растения'):
            e.click('group:things', frames=6)
        e.click('tool:Растения', frames=6)
        f = s.fol()
        check(f['brush']['on'] and not f['brush']['models'], f'[{scale}] «Растения» on from the «Вещи» row, brush empty')
        s.shot('card_empty')

        t0 = s.snap('t0')
        base = ents(t0.decode('utf-8'))
        spot = find_spot(e, base)
        # from the south-west, high enough to see the stroke whole
        CAM = dict(pos=[spot[0] - 650, spot[1] - 650, spot[2] + 1000], ang=[47, 45])
        print(f'[{scale}] open ground at', spot)

        # Alt+click takes the model of a thing on the map: look straight at a rock beside the camera spot
        rocks = set(presets['rocks']['models'])
        cx, cy = spot[0], spot[1]
        target = min((v for v in base.values() if v[0] == 'prop_static' and v[1] in rocks), key=lambda v: math.dist(v[2][:2], (cx, cy)))
        o = target[2]
        s.cam([o[0] - 150, o[1], o[2] + 120], [38, 0])
        v = s.view()
        mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
        under = e.call(cmd='raycast').get('entity') or {}
        print('  under the view centre:', under.get('model'), under.get('id'))
        e.inp({'move': mid}, {'wait': 2}, {'key_down': 'Alt'}, {'wait': 2}, {'click': 'left'}, {'wait': 2}, {'key_up': 'Alt'}, frames=4)
        got = s.fol()['brush']['models']
        check(got == [target[1]], f'[{scale}] Alt+click took {target[1].rsplit("/", 1)[-1]} into the brush: {got}')

        # a set and the density steps
        s.cam(**CAM)
        e.click('foliage:preset:forest', frames=4)
        b = s.fol()['brush']
        check(b['models'] == presets['forest']['models'] and b['preset'] == 'forest', f'[{scale}] «Лес» fills the brush with {len(b["models"])} models')
        d_med = b['density']
        e.click('foliage:density:2', frames=4)
        d_dense = s.fol()['brush']['density']
        e.click('foliage:density:0', frames=4)
        d_sparse = s.fol()['brush']['density']
        check(d_sparse < d_med < d_dense, f'[{scale}] редко < средне < густо: {d_sparse:.3f} {d_med:.3f} {d_dense:.3f}')
        e.click('foliage:density:2', frames=4)
        s.shot('card_forest')

        # «Простой»: the fine numbers wait behind «Тонко…»
        if e.ui().get('simple', True) and e.rect('foliage:fine'):
            hidden = e.rect('foliage:density_value') is None
            e.click('foliage:fine', frames=15)
            shown = e.rect('foliage:density_value') is not None
            s.shot('card_fine')
            check(hidden and shown, f'[{scale}] in «Простой» density, spacing and size open from «Тонко…» (hidden {hidden}, shown {shown})')
            e.click('foliage:fine', frames=15)
        else:
            check(e.rect('foliage:density_value') is not None, f'[{scale}] in «Полный» the fine numbers are on the card')
        check(all(e.rect(f'foliage:model:{k}') for k in range(len(presets['forest']['models']))), f'[{scale}] each brush model has its picture chip')
        t_0 = time.time()
        while time.time() - t_0 < 240 and not (s.st().get('catalog') or {}).get('ready'):
            time.sleep(2)

        # the owner's own set: «+ свой набор», a name, Enter; the tile fills the brush back
        e.click('foliage:own_new', frames=4)
        e.click('foliage:own_name', frames=3)
        e.inp({'text': 'moi les'}, {'key': 'Enter'}, frames=6)
        kits = e.call(cmd='kit')
        check(kits.get('moi les') == presets['forest']['models'], f'[{scale}] «+ свой набор» saved the brush as a set: {list(kits)}')
        e.click('foliage:preset:rocks', frames=4)
        own = [k for k in range(8) if e.rect(f'foliage:own:{k}')]
        if own:
            e.click(f'foliage:own:{own[-1]}', frames=4)
        b = s.fol()['brush']
        check(b['own'] == 'moi les' and b['models'] == presets['forest']['models'], f'[{scale}] the own tile fills the brush again: {b["own"]}')
        s.shot('card_own')

        # over water the ring turns red with the reason, and a stroke there lays nothing
        wet = water_spot(t0.decode('utf-8'))
        if wet:
            # nearly straight down: trees on the bank would hide the ring from a slant
            s.cam([wet[0] - 100, wet[1] - 100, wet[2] + 1100], [82, 45])
            v = s.view()
            c = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
            # a small brush in the middle of the water, so no edge of it reaches the bank
            e.inp({'move': c}, {'wait': 2}, {'wheel': -10}, {'wait': 4}, frames=6)
            blocked = s.fol()['blocked']
            p = s.shot('water')
            check(blocked == 'water' and e.rect('foliage:count'), f'[{scale}] over water: blocked {blocked}, the reason beside the cursor ({p})')
            u_w = s.st()['undo']
            s.stroke([c[0] - 10, c[1]], [c[0] + 10, c[1]], frames=6)
            check(s.fol()['placed'] == 0 and s.st()['undo'] == u_w, f'[{scale}] a stroke over water lays nothing')
            e.inp({'wheel': 10}, frames=4)
            s.cam(**CAM)
        else:
            check(False, f'[{scale}] no water brush found on the map')

        # the wheel over the map sizes the brush
        v = s.view()
        c = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
        r0 = s.fol()['brush']['radius']
        e.inp({'move': c}, {'wait': 2}, {'wheel': 2}, frames=4)
        r1 = s.fol()['brush']['radius']
        check(abs(r1 - r0 * 1.15 ** 2) < 1, f'[{scale}] two wheel notches: radius {r0:.0f} -> {r1:.0f}')
        e.inp({'wheel': -1}, frames=4)
        r = s.fol()['brush']['radius']

        # paint
        u0 = s.st()['undo']
        sp0 = s.fol()['static_props']
        a = [c[0] - (v[2] - v[0]) * 0.18, c[1]]
        bb = [c[0] + (v[2] - v[0]) * 0.18, c[1] + (v[3] - v[1]) * 0.08]
        s.stroke(a, bb, shot='stroke')
        f = s.fol()
        t1 = s.snap('t1')
        e1 = ents(t1.decode('utf-8'))
        new = {k: v for k, v in e1.items() if k not in base}
        models = set(s.fol()['brush']['models'])
        print(f'[{scale}] stroke: placed {f["placed"]}, rejected {f["rejected"]}')
        check(f['placed'] > 3 and len(new) == f['placed'], f'[{scale}] one stroke placed {f["placed"]} things ({len(new)} new in the file)')
        check(s.st()['undo'] == u0 + 1, f'[{scale}] the whole stroke is one undo step ({u0} -> {s.st()["undo"]})')
        check(f['static_props'] == sp0 + len(new) and f['static_limit'] == 16384, f'[{scale}] static models counted {sp0} -> {f["static_props"]} of {f["static_limit"]}')
        check(all(x[0] == 'prop_static' and x[1] in models for x in new.values()), f'[{scale}] only the brush models, as prop_static')
        ok, worst = spacing_ok([x[2] for x in new.values()], s.fol()['brush']['spacing'])
        check(ok, f'[{scale}] new things keep the spacing: closest pair {worst:.0f}')
        near_old = min((math.dist(n[2][:2], o_[2][:2]) for n in new.values() for o_ in base.values() if o_[1]), default=1e9)
        check(near_old >= s.fol()['brush']['spacing'] - 0.6, f'[{scale}] and keep it from things already standing: {near_old:.0f}')
        rays = []
        for n in list(new.values())[:12]:
            h = e.call(cmd='raycast', **{'from': [n[2][0], n[2][1], n[2][2] + 4000]}, dir=[0, 0, -1])
            rays.append(h)
        print('  sample raycast', rays[:1])

        # Shift erases only the brush models: put an unrelated thing in the circle first
        other = next(v for v in base.values() if v[0] == 'prop_static' and v[1] and v[1] not in models)
        cen = [sum(x[2][i] for x in new.values()) / len(new) for i in range(3)]
        e.call(cmd='place', model=other[1], pos=[cen[0] + 20, cen[1] + 20, cen[2] + 200], ground=True)
        e.settle(4)
        t_mid = ents(s.snap('t1b').decode('utf-8'))
        intruder = [k for k in t_mid if k not in e1]
        u1 = s.st()['undo']
        s.stroke(a, bb, mods=('Shift',), shot='erase')
        f = s.fol()
        e2 = ents(s.snap('t2').decode('utf-8'))
        gone = [k for k in t_mid if k not in e2]
        check(f['removed'] > 0 and all(t_mid[k][1] in models for k in gone), f'[{scale}] Shift erased {len(gone)}, all of the brush models')
        check(all(k in e2 for k in intruder), f'[{scale}] the other thing in the circle stays {intruder}')
        check(s.st()['undo'] == u1 + 1, f'[{scale}] the erase stroke is one undo step')

        # «стирать любые вещи»
        e.click('foliage:erase_any', frames=4)
        check(s.fol()['brush']['erase_any'], f'[{scale}] «стирать любые вещи» on')
        s.stroke(a, bb, mods=('Shift',), frames=10)
        e3 = ents(s.snap('t3').decode('utf-8'))
        check(all(k not in e3 for k in intruder), f'[{scale}] with it on, Shift takes the other thing too')
        e.click('foliage:erase_any', frames=4)

        # undo back to the start, byte for byte
        steps = s.st()['undo'] - u0
        for _ in range(steps):
            e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=4)
        tz = s.snap('tz')
        check(tz == t0, f'[{scale}] Ctrl+Z x{steps} gives the map back byte for byte ({len(tz)} vs {len(t0)} bytes)')

        # near the limit: a refusal with the reason
        # (filled through the scatter command as setup, then the stroke must refuse)
        # paint and save through the window
        s.stroke(a, bb, frames=16)
        f = s.fol()
        placed = f['placed']
        oe = s.W + '/owner_edits.json'
        e.inp({'move': c}, {'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=6)
        t_0 = time.time()
        while time.time() - t_0 < 180 and not os.path.exists(oe):
            time.sleep(0.5)
        time.sleep(2)
        check(os.path.exists(oe), f'[{scale}] Ctrl+S wrote owner_edits ({placed} placed)')
        return s, placed
    except Exception:
        s.stop()
        raise


def replay(s, placed):
    import owner_edits as OE
    data = json.load(open(s.W + '/owner_edits.json', encoding='utf-8'))
    base_text = open(s.W + '/base/rp_widowsfield_a1.gen.vmf', encoding='utf-8').read()
    edit_text = open(s.W + '/edit/rp_widowsfield_a1.vmf', encoding='utf-8').read()
    out, rep = OE.apply_text(base_text, data['edits'])
    ops = {}
    for x in data['edits']:
        ops[x['op']] = ops.get(x['op'], 0) + 1
    a = {(v[0], v[1], v[2]) for v in ents(out).values()}
    b = {(v[0], v[1], v[2]) for v in ents(edit_text).values()}
    check(a == b and not rep['stale'], f'[{s.scale}] owner_edits replays onto the generator output: same point entities (differ {len(a ^ b)}), ops {ops}')
    in_base = ents(base_text)
    new = [v for k, v in ents(edit_text).items() if k not in in_base]
    check(len(new) == placed, f'[{s.scale}] {placed} painted things in the saved working copy')
    rp = s.W + '/replayed.vmf'
    open(rp, 'w', encoding='utf-8', newline='\n').write(out)
    return rp, new


def cut(s, rp, new):
    xs, ys = [v[2][0] for v in new], [v[2][1] for v in new]
    # cut.py keeps the brushes wholly inside the box: grow it over the ground pieces under the props
    box = [min(xs) - 200, min(ys) - 200, max(xs) + 200, max(ys) + 200]
    text = open(rp, encoding='utf-8').read()
    w0 = text.index('\nworld\n')
    world = text[w0:text.index('\nentity\n', w0)]
    for m in re.finditer(r'\n\tsolid\n\t\{\n.*?\n\t\}(?=\n)', world, re.S):
        body = m.group(0)
        if 'TOOLS/TOOLSSKYBOX' in body.upper():
            continue
        pts = [tuple(map(float, q.split())) for q in re.findall(r'\(([^)]*)\)', ' '.join(re.findall(r'"plane" "([^"]*)"', body)))]
        lo = [min(q[k] for q in pts) for k in range(2)]
        hi = [max(q[k] for q in pts) for k in range(2)]
        if hi[0] - lo[0] < 6000 and hi[1] - lo[1] < 6000 and lo[0] < box[2] and hi[0] > box[0] and lo[1] < box[3] and hi[1] > box[1]:
            box = [min(box[0], lo[0] - 1), min(box[1], lo[1] - 1), max(box[2], hi[0] + 1), max(box[3], hi[1] + 1)]
    od = s.W + '/cut'
    r = subprocess.run([sys.executable, HERE + '/cut.py', rp, ','.join(str(int(math.floor(b) if k < 2 else math.ceil(b))) for k, b in enumerate(box)), od], capture_output=True, text=True, encoding='utf-8', errors='replace')
    print('  ', r.stdout.strip().replace('\n', '\n   '))
    vmf = od + '/replayed_cut.vmf'
    text = open(vmf, encoding='utf-8').read()
    pts = [tuple(map(float, p.split())) for p in re.findall(r'\(([^)]*)\)', ' '.join(re.findall(r'"plane" "([^"]*)"', text)))]
    lo = [min(p[k] for p in pts) + 48 for k in range(3)]
    hi = [max(p[k] for p in pts) - 48 for k in range(3)]
    inside = [v for v in new if all(lo[k] < v[2][k] < hi[k] for k in range(3))]
    text += ''.join(v[3].lstrip('\n') + '\n' for v in inside)
    open(vmf, 'w', encoding='utf-8', newline='\n').write(text)
    from sites.pipeline import search_dirs
    p = subprocess.run([VBSP, '-game', GAME, '-insert_search_path', ','.join(str(d) for d in search_dirs()), '-nodisp4virtualmesh', vmf[:-4]], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=900)
    log = p.stdout.decode('utf-8', 'replace')
    open(od + '/props.vbsp.log', 'w', encoding='utf-8').write(log)
    bad = [ln for ln in log.splitlines() if re.search(r'error|\*\*\*|failed|staticprop|leak', ln, re.I) and 'Finding displacement neighbors' not in ln]
    n, names = bsp_static_props(vmf[:-4] + '.bsp') if os.path.exists(vmf[:-4] + '.bsp') else (0, [])
    want = {v[1] for v in inside}
    check(p.returncode == 0 and not bad and n >= len(inside) > 0 and want <= {x.lower() for x in names},
          f'[{s.scale}] vbsp++ compiles the piece: {len(inside)} painted props in, {n} in the static prop lump, problems {bad[:3]}')


def limit(scale):
    """Near the prop_static limit a stroke lays what fits and says why it stops; at the limit it refuses."""
    have = sum(1 for v in ents(open(GEN_VMF, encoding='utf-8').read()).values() if v[0] == 'prop_static')
    s = Sand(scale, '_limit', {'WF_STATIC_LIMIT': str(have + 384 + 4)})
    e = s.e
    try:
        base = ents(s.snap('t0').decode('utf-8'))
        spot = find_spot(e, base)
        s.cam([spot[0] - 650, spot[1] - 650, spot[2] + 1000], [47, 45])
        if not e.rect('tool:Растения'):
            e.click('group:things', frames=6)
        e.click('tool:Растения', frames=6)
        e.click('foliage:preset:bushes', frames=4)
        e.click('foliage:density:2', frames=4)
        v = s.view()
        c = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
        s.stroke([c[0] - 15, c[1]], [c[0] + 15, c[1]], frames=8, shot='near_limit')
        f = s.fol()
        print(f'[{scale}] near the limit:', f['placed'], f['refused'])
        check(f['placed'] == 4 and f['refused'] and 'предела' in f['refused'], f'[{scale}] near the limit: 4 laid, the reason given: {f["refused"]}')
        s.stroke([c[0] - 15, c[1] + 40], [c[0] + 15, c[1] + 40], frames=8, shot='at_limit')
        f = s.fol()
        check(f['placed'] == 0 and f['refused'] and 'уберите' in f['refused'], f'[{scale}] at the limit the stroke refuses: {f["refused"]}')
    finally:
        s.stop()


for sc in SCALES:
    s, placed = run(sc)
    s.stop()
    rp, new = replay(s, placed)
    if CUT:
        cut(s, rp, new)
limit(SCALES[0])
print('FAILED' if FAILS else 'ALL OK', len(FAILS))
sys.exit(1 if FAILS else 0)
