"""Frame times of several editor builds on the same scenes, one build at a time.

fps_builds.py --build NAME=EXE [--build ...] [--rounds 2] [--sb DIR] [--vmf PATH] [--out FILE] [--window 1920x1080]

Each round runs every build once, in the order given, alone on the GPU slot and only when the machine's CPU
load (qa_cmp/tools/cpu_free.ps1) is under 90 %. A run opens a sandbox copy of the Widows Field map, then an
empty new map, and on each measures a still view and the camera moving (turning with the right button held;
flying forward with W). Frames are drawn continuously (WF_CONTINUOUS=1) with vsync and every frame limit off,
so a frame time is what a frame costs, not what the monitor or the idle loop allows. Numbers come from the
editor's own `perf` command: median and worst frame, 1 % low, fps over the wall time.
"""
import argparse, json, os, shutil, socket, statistics, subprocess, sys, time

import ownport

HERE = os.path.dirname(os.path.abspath(__file__))
SB0 = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
CPU_FREE = 'C:/Users/user/Desktop/RustyHammer/qa_cmp/tools/cpu_free.ps1'

ap = argparse.ArgumentParser()
ap.add_argument('--build', action='append', required=True, help='NAME=path to rusty-hammer.exe')
ap.add_argument('--rounds', type=int, default=2)
ap.add_argument('--sb', required=True)
ap.add_argument('--vmf', default=SB0 + '/qa/edit0/rp_widowsfield_a1.vmf')
ap.add_argument('--out', default='')
ap.add_argument('--window', default='1920x1080')
ap.add_argument('--secs', type=float, default=6.0)
ap.add_argument('--ports', default=os.environ.get('WF_CHECK_PORTS', '27980-27999'))
ap.add_argument('--scenes', default='wf,new')
A = ap.parse_args()
SB = A.sb
LO, HI = (int(x) for x in A.ports.split('-'))
SCENES = A.scenes.split(',')


def cpu_load():
    out = subprocess.run(['powershell', '-NoProfile', '-File', CPU_FREE], capture_output=True, text=True).stdout.strip()
    try:
        return float(out.split()[-1])
    except (ValueError, IndexError):
        return 100.0


def wait_cpu():
    while True:
        v = cpu_load()
        if v < 90:
            return v
        print(f'  CPU {v} % — waiting', flush=True)
        time.sleep(45)


def free_port():
    for p in range(LO, HI + 1):
        s = socket.socket()
        try:
            s.bind(('127.0.0.1', p))
            return p
        except OSError:
            continue
        finally:
            s.close()
    raise RuntimeError(f'no free port in {A.ports}')


def env(lad):
    e = dict(os.environ)
    e.update({
        'WF_EDIT_DIR': SB + '/edit', 'WF_OUT_DIR': SB + '/out', 'WF_OWNER_EDITS': SB + '/owner_edits.json',
        'WF_SETTINGS': SB + '/settings.json', 'WF_PREFS': SB + '/prefs.json', 'WF_AUTOSAVE_DIR': SB + '/autosave',
        'WF_EDIT_BASE': SB + '/base', 'WF_MAPS_DIR': SB + '/maps', 'LOCALAPPDATA': lad, 'PYTHONIOENCODING': 'utf-8',
        'WF_CONTINUOUS': '1', 'WF_SCALE': '1.0', 'WF_WINDOW': A.window,
    })
    return e


class Ed:
    def __init__(self, exe, tag, lad):
        err = f'{SB}/{tag}.err'

        def spawn(port):
            return subprocess.Popen([exe, '--control', str(port), '--hidden'], env=env(lad), stdout=open(f'{SB}/{tag}.out', 'w'),
                                    stderr=open(err, 'w'), creationflags=0x4000)

        self.proc, self.port = ownport.launch(spawn, free_port, err)
        self.sock = socket.create_connection(('127.0.0.1', self.port), timeout=900)
        self.f = self.sock.makefile('rwb')
        self.n = 0

    def call(self, **c):
        self.n += 1
        c['id'] = self.n
        self.f.write((json.dumps(c, ensure_ascii=False) + '\n').encode())
        self.f.flush()
        line = self.f.readline()
        if not line:
            raise RuntimeError(f'connection closed on {c.get("cmd")} (exit {self.proc.poll()})')
        r = json.loads(line)
        if not r['ok']:
            raise RuntimeError(f"{c.get('cmd')}: {r['error']}")
        return r['result']

    def st(self):
        return self.call(cmd='status')

    def inp(self, steps):
        self.call(cmd='input', steps=steps)
        while self.st()['input_pending']:
            time.sleep(0.02)

    def wait(self, cond, timeout, what):
        t0 = time.time()
        while time.time() - t0 < timeout:
            s = self.st()
            if cond(s):
                return s
            time.sleep(0.25)
        raise RuntimeError(f'timed out: {what}')

    def stop(self):
        try:
            self.call(cmd='quit')
        except Exception:
            pass
        try:
            self.proc.wait(20)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait(60)


def settled(s):
    c = s.get('catalog') or {}
    return s.get('loaded') and not s.get('busy') and c.get('ready', True) and not c.get('thumbs_pending')


def summary(p):
    return {k: p.get(k) for k in ('fps', 'frames', 'ms_p50', 'ms_avg', 'ms_p99', 'ms_max', 'low1_fps', 'hitches_50ms', 'cpu_core_pct')}


def measure(e, secs):
    e.call(cmd='perf', reset=True)
    time.sleep(secs)
    return summary(e.call(cmd='perf', reset=True))


def place(e, cam):
    if isinstance(cam, str):
        e.call(cmd='teleport', name=cam)
    else:
        e.call(cmd='camera', pos=cam[0], ang=cam[1])


def scene(e, name, cam):
    out = {}
    place(e, cam)
    e.inp([{'move': [960, 560]}, {'wait': 20}])
    time.sleep(1.0)
    out['still'] = measure(e, A.secs)
    # turning: right button held, the mouse swept left and right
    e.inp([{'move': [960, 560]}, {'wait': 2}, {'press': 'right'}, {'wait': 2}])
    e.call(cmd='perf', reset=True)
    t0 = time.time()
    k = 0
    while time.time() - t0 < A.secs:
        dx = 300 if (k // 2) % 2 == 0 else -300
        e.inp([{'drag': {'to': [960 + dx, 560], 'frames': 30}}])
        k += 1
    out['turn'] = summary(e.call(cmd='perf', reset=True))
    e.inp([{'release': 'right'}, {'wait': 3}])
    place(e, cam)
    e.inp([{'wait': 10}])
    # flying forward: right button and W held
    e.inp([{'move': [960, 560]}, {'press': 'right'}, {'key_down': 'w'}, {'wait': 2}])
    out['fly'] = measure(e, A.secs)
    e.inp([{'key_up': 'w'}, {'release': 'right'}, {'wait': 3}])
    e.call(cmd='window_shot', path=f'{SB}/shots/{name}.png')
    return out


def prepare(exe, name):
    for d in ('edit', 'out', 'autosave', 'base', 'bin', 'shots', 'maps'):
        os.makedirs(f'{SB}/{d}', exist_ok=True)
    shutil.copy2(A.vmf, SB + '/edit/rp_widowsfield_a1.vmf')
    for f in ('owner_edits.json', 'prefs.json'):
        if os.path.exists(f'{SB}/{f}'):
            os.remove(f'{SB}/{f}')
    shutil.rmtree(SB + '/autosave', ignore_errors=True)
    os.makedirs(SB + '/autosave')
    shutil.rmtree(SB + '/maps', ignore_errors=True)
    os.makedirs(SB + '/maps')
    with open(SB + '/settings.json', 'w', encoding='utf-8') as f:
        json.dump({'vsync': False, 'fps_limit': 0, 'background_fps': 0, 'ui_scale': 1.0, 'tour_done': True, 'preset_auto': True,
                   'preset': 0, 'hints': True, 'problem_marks': True, 'ground_grid': False}, f)
    dst = f'{SB}/bin/rhfps_{name}.exe'
    shutil.copy2(exe, dst)
    return dst


WF_CAM = 'hamlet_street'
NEW_CAM = ([-900.0, -900.0, 300.0], [18.0, 45.0])


def run(name, exe, rnd):
    exe = prepare(exe, name)
    lad = f'{SB}/lad_{name}'
    os.makedirs(lad, exist_ok=True)
    load = wait_cpu()
    print(f'[{name} r{rnd}] CPU load {load} %', flush=True)
    res = {'cpu_before': load}
    e = Ed(exe, f'{name}_r{rnd}', lad)
    try:
        e.wait(lambda s: s.get('loaded'), 900, 'map load')
        e.wait(settled, 900, 'catalogue and thumbnails')
        if 'wf' in SCENES:
            res['wf'] = scene(e, f'{name}_r{rnd}_wf', WF_CAM)
            print(f'[{name} r{rnd}] wf', json.dumps(res['wf']), flush=True)
        if 'new' in SCENES:
            e.call(cmd='new_map', name='fps', size='small', ground='grass', time='day', dir=f'{SB}/maps/fps_{name}_{rnd}', force=True)
            time.sleep(1.0)
            e.wait(lambda s: s.get('loaded') and not s.get('busy'), 600, 'new map')
            e.wait(settled, 300, 'settled after new map')
            res['new'] = scene(e, f'{name}_r{rnd}_new', NEW_CAM)
            print(f'[{name} r{rnd}] new', json.dumps(res['new']), flush=True)
    finally:
        e.stop()
    res['cpu_after'] = cpu_load()
    return res


def main():
    builds = [b.split('=', 1) for b in A.build]
    out = {'window': A.window, 'secs': A.secs, 'runs': {}}
    path = A.out or f'{SB}/fps_{time.strftime("%Y%m%d-%H%M%S")}.json'
    for rnd in range(1, A.rounds + 1):
        for name, exe in builds:
            try:
                out['runs'].setdefault(name, []).append(run(name, exe, rnd))
            except Exception as x:
                print(f'[{name} r{rnd}] FAILED: {x}', flush=True)
                out['runs'].setdefault(name, []).append({'error': str(x)})
            with open(path, 'w', encoding='utf-8') as f:
                json.dump(out, f, ensure_ascii=False, indent=1)
    print('scene  mode   ' + '  '.join(f'{n:>22}' for n, _ in builds))
    for sc in SCENES:
        for mode in ('still', 'turn', 'fly'):
            cells = []
            for n, _ in builds:
                rs = [r[sc][mode] for r in out['runs'].get(n, []) if sc in r]
                if not rs:
                    cells.append(f'{"-":>22}')
                    continue
                p50 = '/'.join(f'{r["ms_p50"]}' for r in rs)
                mx = '/'.join(f'{r["ms_max"]}' for r in rs)
                cells.append(f'{p50 + " ms ^" + mx:>22}')
            print(f'{sc:6} {mode:6} ' + '  '.join(cells))
    print('->', path)


if __name__ == '__main__':
    main()
