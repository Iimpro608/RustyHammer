"""Light modes against «Ночь», «Небо карты», shadow quality, «Освещённость», layers, reopening the map, a plain VMF
and a finished build, all through input. Each walk ends in a state; its frame must match the frame of the same state
reached by the shortest path in a fresh editor, and moon shadows must be there exactly when the state has them
(a lit/shadowed ground pixel pair found from the fast view with and without shadows).

usage: light_matrix.py [--quick] [--no-build]
Sandbox: sb8lib's (sb8, port 27735), or WF_SB / WF_PORT / WF_EXE for another one. Windows scale 1.0 expected."""
import json, os, random, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from PIL import Image
import sb8lib
from sb8lib import check, FAILS

if os.environ.get('WF_SB'):
    sb8lib.W = os.environ['WF_SB']
    sb8lib.SHOTS = sb8lib.W + '/shots'
if os.environ.get('WF_PORT'):
    sb8lib.PORT = int(os.environ['WF_PORT'])
if os.environ.get('WF_EXE'):
    sb8lib.EXE = os.environ['WF_EXE']
W = sb8lib.W
os.makedirs(sb8lib.SHOTS, exist_ok=True)
QUICK = '--quick' in sys.argv
BUILD = '--no-build' not in sys.argv

# a street corner of the hamlet: a wall, open ground and trees; the moon throws their shadows into the view
CAM = dict(pos=[-13350, -420, 260], ang=[25, 45])
MODES = ['Ровный свет', 'Как в игре (быстро)', 'Как в игре (запечённый)']
LAYER = 'trees'
# a map with its own light_environment or fog opens with them shown in the flat view too
DEFAULT = dict(mode=0, night=True, sky=True, overlay=False, q=2, trees=True)


def canon(s):
    """What the picture depends on: night and sky only in the flat view, shadow quality only in the fast one."""
    if s['mode'] == 0:
        return (0, s['night'], s['sky'], None, None, s['trees'])
    return (s['mode'], True, True, s['overlay'], s['q'] if s['mode'] == 1 else None, s['trees'])


def moon_shadow(s):
    return s['mode'] == 1 and s['q'] >= 1


def port_free():
    import socket
    with socket.socket() as so:
        return so.connect_ex(('127.0.0.1', sb8lib.PORT)) != 0


class Run:
    def __init__(self, tag):
        t0 = time.time()
        while not port_free():
            if time.time() - t0 > 20:
                raise RuntimeError(f'port {sb8lib.PORT} is held by another editor')
            time.sleep(0.5)
        self.e = sb8lib.Ed(tag)
        self.tag = tag
        self.e.wait_loaded()
        self.wait_scene()
        self.e.key('Escape', frames=6)
        if not self.e.rect('menu:Вид'):
            # «Простой» hides the «Вид» and «Слои» menus: the full interface
            m = self.e.rect('mode')
            self.e.click_at(m[0] + (m[2] - m[0]) * 0.75, (m[1] + m[3]) / 2, frames=8)
            if not self.e.rect('menu:Вид'):
                raise RuntimeError('no «Вид» menu after switching to the full interface')
        self.cam()
        self.s = dict(DEFAULT)
        # layers are kept with the project between runs
        self.s['trees'] = self.trees_shown()

    def trees_shown(self):
        layers = {l['code']: l['visible'] for l in self.e.call(cmd='list', limit=1)['layers']['layers']}
        return layers.get(LAYER, True)

    def wait_scene(self, timeout=120):
        t0 = time.time()
        while time.time() - t0 < timeout:
            st = self.e.call(cmd='status')
            if st.get('loaded') and self.e.rect('light:mode'):
                return st
            time.sleep(0.3)
        raise RuntimeError('light bar never showed')

    def cam(self):
        self.e.call(cmd='camera', **CAM)
        self.e.settle(6)

    def light(self):
        return self.e.call(cmd='status').get('light') or {}

    def env(self):
        return self.e.call(cmd='status').get('env') or {}

    # ---- input
    def seg(self, k):
        q = self.e.rect('light:mode')
        w = (q[2] - q[0]) / 3
        return [q[0] + w * (k + 0.5), (q[1] + q[3]) / 2]

    def mode(self, k):
        self.e.click_at(*self.seg(k), frames=6)
        self.s['mode'] = k

    def night(self):
        self.e.key('n', frames=6)
        if self.s['mode'] == 0:
            self.s['night'] = not self.s['night']

    def sky(self):
        self.e.click('menu:Вид', frames=6)
        r = self.e.rect('view:sky')
        if r is None:
            raise RuntimeError('no view:sky in the menu')
        self.e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=6)
        self.e.key('Escape', frames=6)
        if self.s['mode'] == 0:
            self.s['sky'] = not self.s['sky']

    def overlay(self):
        if self.s['mode'] == 0:
            return
        self.e.click('light:overlay', frames=6)
        self.s['overlay'] = not self.s['overlay']

    def quality(self, k):
        if self.s['mode'] == 0:
            return
        self.e.click('light:quality', frames=8)
        self.e.click(f'light:q{k}', frames=8)
        self.s['q'] = k

    def layer(self):
        self.e.click('menu:Слои', frames=6)
        self.e.click(f'layer:{LAYER}', frames=6)
        self.e.key('Escape', frames=6)
        self.s['trees'] = not self.s['trees']

    def reopen(self):
        """Ctrl+W to the start screen, the working copy again from its button."""
        self.e.inp({'key_down': 'Control'}, {'key': 'w'}, {'key_up': 'Control'}, frames=10)
        t0 = time.time()
        while not self.e.rect('start:wf'):
            if time.time() - t0 > 60:
                raise RuntimeError('start screen did not come')
            time.sleep(0.3)
        self.e.click('start:wf', frames=10)
        self.wait_scene()
        self.cam()
        self.s['trees'] = self.trees_shown()

    def do(self, op):
        name, *arg = op.split(':')
        getattr(self, name)(*[int(a) for a in arg])

    # ---- frames
    def settle(self, timeout=60):
        """Until the light is read, laid out and the exposure has stopped adapting."""
        self.e.settle(6)
        t0 = time.time()
        last, same = None, 0
        while time.time() - t0 < timeout:
            l = self.light()
            if 'exposure' not in l:
                # a build without the exposure in its status: give the light time
                time.sleep(4)
                break
            exp = round(l.get('exposure') or 0, 3)
            # one equal pair can fall inside a redraw that has not reached the exposure yet: wait for 1.5 s
            # of the same value with nothing busy
            same = same + 1 if not l.get('busy') and exp == last else 0
            if same >= 3 and time.time() - t0 >= 1.0:
                break
            last = exp
            time.sleep(0.5)
        self.e.settle(10)
        time.sleep(0.5)

    def frame(self, name):
        # the pointer left on the light bar keeps its tooltip over the compared area
        v = self.e.ui().get('view_rect') or [88, 38, 1246, 872]
        self.e.inp({'move': [v[0] + 4, v[1] + 4]}, frames=3)
        # a refusal (night in a game view) shows a notice over the view for 4 s
        t0 = time.time()
        while self.e.rect('toast') and time.time() - t0 < 6:
            time.sleep(0.5)
        self.settle()
        p = self.e.shot(name)
        return p, np.asarray(Image.open(p).convert('RGB')).astype(np.float32)

    def crop(self):
        v = self.e.ui().get('view_rect') or [88, 38, 1246, 872]
        bar = self.e.rect('light:mode')
        y1 = int(bar[1]) - 12 if bar else int(v[3])
        return int(v[0]) + 2, int(v[1]) + 2, int(v[2]) - 2, y1

    def stop(self):
        try:
            self.e.stop()
        except Exception:
            # TerminateProcess returned but the process is slow to go: wait for it, it holds the port
            self.e.proc.wait(120)


def diff(a, b, box):
    x0, y0, x1, y1 = box
    d = np.abs(a[y0:y1, x0:x1] - b[y0:y1, x0:x1]).max(axis=2)
    return float(d.mean()), float((d > 24).mean())


def lum(img, p):
    x, y = p
    return float(img[y - 2:y + 3, x - 2:x + 3].mean())


def quality_marked(r):
    r.mode(1)
    r.e.click('light:quality', frames=8)
    ok = r.e.rect('light:q0') is not None
    r.e.key('Escape', frames=6)
    r.mode(0)
    return ok


def find_probe(r):
    """A ground pixel the moon shadow darkens and one beside it it leaves alone, from the fast view at «без теней» and «низкое»."""
    r.mode(1)
    r.quality(0)
    _, a = r.frame('probe_q0')
    r.quality(1)
    _, b = r.frame('probe_q1')
    box = r.crop()
    x0, y0, x1, y1 = box
    la, lb = a.mean(axis=2), b.mean(axis=2)
    drop = np.zeros_like(la)
    drop[y0:y1, x0:x1] = la[y0:y1, x0:x1] - lb[y0:y1, x0:x1]
    # 5x5 mean so a single noisy pixel does not win
    k = np.ones(5) / 5
    sm = np.apply_along_axis(lambda m: np.convolve(m, k, 'same'), 0, np.apply_along_axis(lambda m: np.convolve(m, k, 'same'), 1, drop))
    bright = np.zeros_like(la)
    bright[y0:y1, x0:x1] = la[y0:y1, x0:x1]
    sm[bright < 25] = 0
    ys, xs = np.unravel_index(np.argsort(sm, axis=None)[::-1][:400], sm.shape)
    for y, x in zip(ys, xs):
        if sm[y, x] < 8:
            break
        best = None
        for dy in range(-60, 61, 4):
            for dx in range(-60, 61, 4):
                yy, xx = y + dy, x + dx
                if not (y0 + 3 <= yy < y1 - 3 and x0 + 3 <= xx < x1 - 3):
                    continue
                if abs(sm[yy, xx]) < 1.5 and abs(la[yy, xx] - la[y, x]) < 12:
                    dd = dx * dx + dy * dy
                    if best is None or dd < best[0]:
                        best = (dd, (int(xx), int(yy)))
        if best:
            shadow, lit = (int(x), int(y)), best[1]
            return dict(shadow=shadow, lit=lit, q0=lum(a, lit) / max(lum(a, shadow), 1), q1=lum(b, lit) / max(lum(b, shadow), 1))
    return None


def path_to(r, s):
    """The shortest input path from the defaults to state s."""
    if s['trees'] != r.s['trees']:
        r.layer()
    if s['mode'] == 0:
        if s['night'] != r.s['night']:
            r.night()
        if s['sky'] != r.s['sky']:
            r.sky()
        return
    r.mode(s['mode'])
    if s['q'] != DEFAULT['q']:
        r.quality(s['q'])
    if s['overlay']:
        r.overlay()


REFS = {}
PROBE = {}
NOISE = [2.0, 0.004]


def reference(s):
    key = canon(s)
    if key in REFS:
        return REFS[key]
    r = Run('lm_ref')
    try:
        path_to(r, s)
        name = 'ref_' + '_'.join(str(x) for x in key)
        p, img = r.frame(name)
        REFS[key] = (p, img, r.crop())
    finally:
        r.stop()
    return REFS[key]


def facts(r, p, img):
    """What judge needs from a run, taken before it stops: only one editor may hold the port."""
    return dict(s=dict(r.s), p=p, img=img, light=r.light(), env=r.env())


def judge(label, fx):
    s, p, img, l, env = fx['s'], fx['p'], fx['img'], fx['light'], fx['env']
    key = canon(s)
    rp, ref, box = reference(s)
    m, f = diff(img, ref, box)
    same = m < NOISE[0] and f < NOISE[1]
    want_mode = MODES[s['mode']]
    check(l.get('mode') == want_mode, f'{label}: mode {l.get("mode")} (want {want_mode})')
    if l.get('moons') is not None:
        moons = 1 if (s['mode'] != 0 or s['night']) else 0
        check(l['moons'] == moons, f'{label}: {l["moons"]} moon(s), want {moons}')
        if s['mode'] != 1:
            check(l['shadow_lights'] == 0, f'{label}: {l["shadow_lights"]} shadowed lights outside the fast view')
    check(bool(env.get('night')) == (s['mode'] != 0 or s['night']), f'{label}: env night {env.get("night")}')
    check(bool(env.get('sky')) == (s['mode'] != 0 or s['sky']), f'{label}: env sky {env.get("sky")}')
    check(same, f'{label}: frame vs direct path mean {m:.2f}, >24: {f * 100:.2f}% ({os.path.basename(p)} vs {os.path.basename(rp)}) key {key}')
    if PROBE and s['trees']:
        ratio = lum(img, PROBE['lit']) / max(lum(img, PROBE['shadow']), 1)
        if s['mode'] == 1 and not s['overlay']:
            want = PROBE['q1'] if moon_shadow(s) else PROBE['q0']
            other = PROBE['q0'] if moon_shadow(s) else PROBE['q1']
            check(abs(ratio - want) < abs(ratio - other), f'{label}: probe lit/shadow {ratio:.2f} (shadows {"on" if moon_shadow(s) else "off"}: {want:.2f}, other {other:.2f})')
    return same


WALKS = [
    # the owner's report: night switched while the game light and its shadows are on
    ('fast_night_twice', ['mode:1', 'quality:1', 'night', 'night']),
    ('fast_night_once', ['mode:1', 'night']),
    ('fast_night_then_flat', ['mode:1', 'night', 'mode:0']),
    ('night_fast_flat', ['night', 'mode:1', 'mode:0']),
    ('baked_night_fast', ['mode:2', 'night', 'night', 'mode:1']),
    ('fast_q3_overlay_night_flat_fast', ['mode:1', 'quality:3', 'overlay', 'night', 'overlay', 'mode:0', 'night', 'mode:1']),
    ('sky_fast_flat', ['sky', 'mode:1', 'mode:0']),
    ('fast_flat_sky_off', ['mode:1', 'mode:0']),
    ('fast_sky_flat', ['mode:1', 'sky', 'mode:0']),
    ('layer_baked_night_layer_fast', ['layer', 'mode:2', 'night', 'layer', 'mode:1']),
    ('fast_reopen', ['mode:1', 'reopen']),
    ('fast_reopen_flat', ['mode:1', 'reopen', 'mode:0']),
    ('night_reopen_fast_flat', ['night', 'reopen', 'mode:1', 'mode:0']),
    ('baked_reopen_night', ['mode:2', 'reopen', 'night']),
    ('quality_cycle', ['mode:1', 'quality:0', 'night', 'quality:3', 'mode:2', 'quality:1', 'mode:1']),
]
if QUICK:
    WALKS = WALKS[:6]


def random_walks(n, length, seed):
    rnd = random.Random(seed)
    ops = ['mode:0', 'mode:1', 'mode:2', 'night', 'sky', 'overlay', 'quality:0', 'quality:1', 'quality:3', 'layer']
    return [(f'random{seed}_{i}', [rnd.choice(ops) for _ in range(length)]) for i in range(n)]


def plain_vmf(path):
    """A floor, a wall, moon, fog and one light: a map that is not the working copy and has no BSP."""
    def box(i, a, b, mat):
        (x0, y0, z0), (x1, y1, z1) = a, b
        planes = [
            ((x0, y1, z1), (x1, y1, z1), (x1, y0, z1)), ((x0, y0, z0), (x1, y0, z0), (x1, y1, z0)),
            ((x0, y1, z1), (x0, y0, z1), (x0, y0, z0)), ((x1, y1, z0), (x1, y0, z0), (x1, y0, z1)),
            ((x1, y1, z1), (x0, y1, z1), (x0, y1, z0)), ((x1, y0, z0), (x0, y0, z0), (x0, y0, z1)),
        ]
        sides = ''.join(
            f'\t\tside\n\t\t{{\n\t\t\t"id" "{i * 10 + k}"\n\t\t\t"plane" "({p[0][0]} {p[0][1]} {p[0][2]}) ({p[1][0]} {p[1][1]} {p[1][2]}) ({p[2][0]} {p[2][1]} {p[2][2]})"\n'
            f'\t\t\t"material" "{mat}"\n\t\t\t"uaxis" "[1 0 0 0] 0.25"\n\t\t\t"vaxis" "[0 -1 0 0] 0.25"\n\t\t\t"lightmapscale" "16"\n\t\t}}\n'
            for k, p in enumerate(planes))
        return f'\tsolid\n\t{{\n\t\t"id" "{i}"\n{sides}\t}}\n'
    ents = [
        ('light_environment', {'origin': '0 0 300', 'angles': '0 35 0', 'pitch': '-40', '_light': '170 185 215 180', '_ambient': '105 120 150 50'}),
        ('env_fog_controller', {'origin': '0 64 300', 'fogenable': '1', 'fogcolor': '33 38 48', 'fogstart': '650', 'fogend': '5200', 'fogmaxdensity': '0.9'}),
        ('light', {'origin': '200 -150 120', '_light': '255 160 80 300'}),
        ('info_player_start', {'origin': '-200 -200 16', 'angles': '0 0 0'}),
    ]
    out = 'versioninfo\n{\n\t"editorversion" "400"\n\t"mapversion" "1"\n\t"formatversion" "100"\n}\n'
    out += 'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n'
    out += box(2, (-1024, -1024, -16), (1024, 1024, 0), 'concrete/concretefloor001a') + box(3, (-32, -400, 0), (32, 400, 256), 'brick/brickwall001a') + '}\n'
    for n, (cls, kv) in enumerate(ents):
        out += 'entity\n{\n\t"id" "%d"\n\t"classname" "%s"\n' % (100 + n, cls) + ''.join(f'\t"{k}" "{v}"\n' for k, v in kv.items()) + '}\n'
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, 'w', encoding='utf-8').write(out)


def main():
    print(f'sandbox {W}, port {sb8lib.PORT}, exe {sb8lib.EXE}')
    # noise floor: the same state twice in a row
    r = Run('lm_probe')
    try:
        if not r.s['trees']:
            r.layer()
        _, a = r.frame('noise_a')
        time.sleep(2)
        _, b = r.frame('noise_b')
        m, f = diff(a, b, r.crop())
        NOISE[0] = max(NOISE[0], m * 3 + 0.5)
        NOISE[1] = max(NOISE[1], f * 3 + 0.001)
        print(f'noise floor: mean {m:.2f}, >24 {f * 100:.3f}% -> thresholds {NOISE[0]:.2f}, {NOISE[1] * 100:.2f}%')
        saved = W + '/lm_probe.json'
        if r.e.rect('light:mode') and not quality_marked(r):
            # an older build without marks on the quality list: the pair found on a newer one, same camera
            probe = json.load(open(saved)) if os.path.exists(saved) else None
        else:
            probe = find_probe(r)
            if probe:
                json.dump(probe, open(saved, 'w'))
        check(probe is not None, f'a lit/shadowed ground pair under the moon in view: {probe}')
        if probe:
            PROBE.update(probe)
            check(probe['q1'] > probe['q0'] * 1.25, f'moon shadow darkens the probe: lit/shadow {probe["q0"]:.2f} without, {probe["q1"]:.2f} with')
    finally:
        r.stop()

    walks = WALKS + random_walks(2 if QUICK else 4, 8, 11)
    for name, ops in walks:
        r = Run('lm_' + name[:24])
        try:
            for op in ops:
                r.do(op)
            p, img = r.frame(name)
            print(f'-- {name}: {" ".join(ops)} -> {canon(r.s)}')
            fx = facts(r, p, img)
        except Exception as ex:
            check(False, f'{name}: {ex}')
            fx = None
        finally:
            r.stop()
        if fx:
            judge(name, fx)

    # a plain VMF without a BSP: game light from its own entities, no build light from another map
    plain = W + '/plain/lm_plain.vmf'
    plain_vmf(plain)
    r = Run('lm_plain')
    try:
        r.mode(2)
        r.settle()
        l = r.light()
        check(l.get('bsp') and 'lm_plain' not in l['bsp'], f'working copy baked: build {l.get("bsp")}')
        r.e.call(cmd='open', path=plain)
        r.wait_scene()
        r.e.call(cmd='camera', pos=[-600, -700, 300], ang=[20, 45])
        r.settle()
        l = r.light()
        check(not l.get('bsp') and l.get('error'), f'plain VMF, baked: no other map\'s build ({l.get("bsp")}), says {l.get("error") or l.get("status")}')
        print(r.e.shot('plain_baked'))
        r.mode(1)
        r.night()
        r.settle()
        l, env = r.light(), r.env()
        check(env.get('night') and l.get('moons') in (None, 1), f'plain VMF, fast after N: night {env.get("night")}, moons {l.get("moons")}')
        print(r.e.shot('plain_fast'))
        r.mode(0)
        r.settle()
        env = r.env()
        # it has its own light and fog, so the flat view keeps them on
        check(env.get('night'), f'plain VMF back to flat: night {env.get("night")}')
        r.e.inp({'key_down': 'Control'}, {'key': 'w'}, {'key_up': 'Control'}, frames=10)
        t0 = time.time()
        while not r.e.rect('start:wf') and time.time() - t0 < 60:
            time.sleep(0.3)
        print(r.e.shot('start_after_plain'))
        r.e.click('start:wf', frames=10)
        r.wait_scene()
        r.cam()
        r.mode(1)
        p, img = r.frame('after_plain_fast')
        r.s = dict(DEFAULT, mode=1, trees=r.trees_shown())
        fx = facts(r, p, img)
    except Exception as ex:
        check(False, f'plain VMF: {ex}')
        fx = None
    finally:
        r.stop()
    if fx:
        judge('after plain VMF, fast', fx)

    if BUILD:
        # a finished build replaces the light of the baked view; an earlier run's build would be reused as up to date
        for f in ('rp_wf_edit.bsp', 'final/rp_wf_edit.bsp', '.buildstate.json'):
            if os.path.exists(f'{W}/out/{f}'):
                os.remove(f'{W}/out/{f}')
        r = Run('lm_build')
        try:
            r.mode(2)
            r.settle()
            before = r.light().get('bsp')
            r.e.click('tool:Собрать', frames=8)
            for _ in range(60):
                if (r.e.call(cmd='compile', op='status').get('plan') or {}).get('draft'):
                    break
                time.sleep(1)
            r.e.settle(6)
            r.e.click('build:mode:draft')
            r.e.click('build:go', frames=8)
            t0 = time.time()
            s = {}
            while time.time() - t0 < 900:
                s = r.e.call(cmd='compile', op='status')
                j = s.get('job') or {}
                if j and not j.get('running'):
                    break
                time.sleep(2)
            s = s.get('job') or {}
            print('build:', json.dumps(s, ensure_ascii=False)[:300])
            r.e.key('Escape', frames=6)
            t0 = time.time()
            while time.time() - t0 < 60:
                l = r.light()
                if l.get('bsp') and l['bsp'] != before and not l.get('busy'):
                    break
                time.sleep(1)
            l = r.light()
            check(l.get('bsp') != before and 'rp_wf_edit' in (l.get('bsp') or ''), f'after the build the baked view reads it: {before} -> {l.get("bsp")} ({l.get("status")})')
            r.cam()
            print(r.e.shot('after_build_baked'))
        except Exception as ex:
            check(False, f'build: {ex}')
        finally:
            r.stop()

    print('ALL OK' if not FAILS else f'{len(FAILS)} FAILED')
    sys.exit(1 if FAILS else 0)


if __name__ == '__main__':
    main()
