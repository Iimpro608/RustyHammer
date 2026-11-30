"""Speed of the editor on the real map, measured through the control port of a hidden window.

perf.py [--exe PATH] [--sb DIR] [--port N] [--vmf PATH] [--only a,b] [--out FILE]

Every number is measured, nothing estimated: load stages come from the loader's own stage times,
frame times from `perf` (time between frames, 1 % / 0.1 % lows, hitches over 50 ms), CPU and RAM of
the editor process, GPU memory from the renderer's allocator. Flights hold the right button and W
through `input`, as a hand would. The sandbox keeps every path (settings, data folder, autosave,
working copy) away from the owner's files; the editor is stopped by its own PID.
"""
import argparse, json, os, re, shutil, socket, subprocess, sys, time

import ownport

SB0 = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
ap = argparse.ArgumentParser()
ap.add_argument('--exe', default=SB0 + '/apptarget/release/rusty-hammer.exe')
ap.add_argument('--sb', default=SB0 + '/perf')
ap.add_argument('--port', type=int, default=27810)
ap.add_argument('--vmf', default=SB0 + '/qa/edit0/rp_widowsfield_a1.vmf')
ap.add_argument('--only', default='')
ap.add_argument('--out', default='')
ap.add_argument('--fly', type=float, default=5.0, help='seconds per flight')
A = ap.parse_args()
SB = A.sb
ONLY = set(x for x in A.only.split(',') if x)
RES = {}


def want(k):
    return not ONLY or k in ONLY


def env(lad, extra=None):
    e = dict(os.environ)
    e.update({
        'WF_EDIT_DIR': SB + '/edit', 'WF_OUT_DIR': SB + '/out', 'WF_OWNER_EDITS': SB + '/owner_edits.json',
        'WF_SETTINGS': SB + '/settings.json', 'WF_PREFS': SB + '/prefs.json', 'WF_AUTOSAVE_DIR': SB + '/autosave',
        'WF_EDIT_BASE': SB + '/base', 'LOCALAPPDATA': lad, 'PYTHONIOENCODING': 'utf-8',
    })
    e.update(extra or {})
    return e


class Ed:
    def __init__(self, tag, lad, args=(), extra=None):
        self.t_spawn = time.time()
        self.logf = f'{SB}/{tag}.log'
        self.log = open(self.logf, 'w')
        self.proc = ownport.start(lambda: subprocess.Popen([SB + '/bin/rhperf.exe', '--control', str(A.port), '--hidden', *args], env=env(lad, extra), stdout=self.log, stderr=subprocess.STDOUT), tag)
        self.n = 0
        ownport.wait(self.proc, A.port, self.logf, 120)
        while True:
            try:
                self.sock = socket.create_connection(('127.0.0.1', A.port), timeout=900)
                break
            except OSError:
                if self.proc.poll() is not None:
                    raise RuntimeError(f'editor exited {self.proc.returncode}')
                if time.time() - self.t_spawn > 120:
                    raise RuntimeError('no control port')
                time.sleep(0.05)
        self.t_port = time.time() - self.t_spawn
        self.f = self.sock.makefile('rwb')

    def call(self, **c):
        self.n += 1
        c['id'] = self.n
        self.f.write((json.dumps(c) + '\n').encode())
        self.f.flush()
        r = json.loads(self.f.readline())
        if not r['ok']:
            raise RuntimeError(f"{c.get('cmd')}: {r['error']}")
        return r['result']

    def st(self):
        return self.call(cmd='status')

    def perf(self, reset=True):
        return self.call(cmd='perf', reset=reset)

    def frames(self, n):
        self.call(cmd='input', steps=[{'wait': n}])
        while self.st()['input_pending']:
            time.sleep(0.01)

    def inp(self, steps):
        self.call(cmd='input', steps=steps)
        while self.st()['input_pending']:
            time.sleep(0.01)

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


def fresh_profile(name):
    lad = f'{SB}/lad_{name}'
    shutil.rmtree(lad, ignore_errors=True)
    os.makedirs(lad)
    return lad


def setup():
    for d in ('edit', 'out', 'autosave', 'base', 'bin', 'shots'):
        os.makedirs(f'{SB}/{d}', exist_ok=True)
    shutil.copy2(A.exe, SB + '/bin/rhperf.exe')
    shutil.copy2(A.vmf, SB + '/edit/rp_widowsfield_a1.vmf')
    for f in ('settings.json', 'prefs.json', 'owner_edits.json'):
        if os.path.exists(f'{SB}/{f}'):
            os.remove(f'{SB}/{f}')
    shutil.rmtree(SB + '/autosave', ignore_errors=True)
    os.makedirs(SB + '/autosave')


def summary(p):
    keys = ('fps', 'ms_avg', 'ms_p99', 'ms_p999', 'ms_max', 'low1_fps', 'low01_fps', 'hitches_50ms', 'cpu_pct', 'cpu_core_pct', 'ram_mb', 'gpu_mem', 'worst')
    return {k: p.get(k) for k in keys}


def wait(e, cond, timeout=300, step=0.05):
    t0 = time.time()
    while time.time() - t0 < timeout:
        s = e.st()
        if cond(s):
            return time.time() - t0, s
        time.sleep(step)
    return None, e.st()


def start_screen(tag, lad):
    t0 = time.time()
    e = Ed(tag, lad, ['--start'])
    dt, s = wait(e, lambda s: s.get('start_screen') and s.get('fps'), 120, 0.02)
    first = time.time() - t0
    e.perf()
    e.frames(30)
    p = e.perf()
    e.stop()
    return {'port_s': round(e.t_port, 2), 'start_screen_s': round(first, 2), 'start_fps': p.get('fps'), 'ram_mb': p.get('ram_mb')}


def open_map(tag, lad):
    """No arguments: the working copy opens at once, as the .bat does."""
    t0 = time.time()
    e = Ed(tag, lad)
    dt, s = wait(e, lambda s: s.get('loaded'), 600, 0.02)
    usable = time.time() - t0
    stages = s.get('load_stages')
    e.perf()
    # everything settled: catalogue ready and tagged, no job, thumbnails done
    dt2, s2 = wait(e, lambda s: (s.get('catalog') or {}).get('ready') and not s.get('busy') and not (s.get('catalog') or {}).get('thumbs_pending'), 600, 0.1)
    settled = time.time() - t0
    p = e.perf()
    return e, {'usable_s': round(usable, 2), 'load_s': s.get('load_s'), 'settled_s': round(settled, 2), 'stages': stages,
               'counts': s.get('counts'), 'settle_frames': summary(p)}


def dur(stages):
    out = []
    for i, (n, t) in enumerate(stages or []):
        nxt = stages[i + 1][1] if i + 1 < len(stages) else None
        out.append((n, t, None if nxt is None else round(nxt - t, 2)))
    return out


def fly(e, place, secs, tag, up=0.0, pitch=None):
    """Teleport, settle, then right button + W for `secs`."""
    c = e.call(cmd='teleport', name=place)
    if up or pitch is not None:
        pos = c['pos'] if 'pos' in c else None
        ang = c.get('ang')
        if pos:
            e.call(cmd='camera', pos=[pos[0], pos[1], pos[2] + up], ang=[pitch if pitch is not None else ang[0], ang[1]])
    e.frames(20)
    # still frames: what the view costs when nothing moves but frames keep coming
    e.perf()
    time.sleep(1.5)
    still = e.perf()
    n = int(secs * 60)
    e.inp([{'move': [660, 450]}, {'press': 'right'}, {'key_down': 'w'}, {'wait': 2}])
    e.perf()
    t0 = time.time()
    while time.time() - t0 < secs:
        time.sleep(0.25)
    p = e.perf()
    e.inp([{'key_up': 'w'}, {'release': 'right'}, {'wait': 3}])
    shot = f'{SB}/shots/{tag}.png'
    e.call(cmd='window_shot', path=shot)
    return {'still': summary(still), 'fly': summary(p), 'shot': shot}


def solids(vmf, n):
    """Ids of the first `n` plain (not displacement) world brushes."""
    ids, cur, disp, depth, in_world = [], None, False, 0, False
    with open(vmf, encoding='utf-8', errors='replace') as f:
        lines = f.read().split('\n')
    i = 0
    world = False
    stack = []
    for raw in lines:
        l = raw.strip()
        if l == '{':
            stack.append(prev)
            if prev == 'solid' and stack[:-1] == ['world']:
                cur, disp = None, False
            continue
        if l == '}':
            top = stack.pop() if stack else None
            if top == 'solid' and stack == ['world'] and cur is not None and not disp:
                ids.append(cur)
                if len(ids) >= n:
                    break
            continue
        prev = l.strip('"')
        if stack == ['world', 'solid'] and l.startswith('"id"') and cur is None:
            cur = int(re.findall(r'"(\d+)"', l)[0])
        if stack and stack[-1] == 'dispinfo' or l == 'dispinfo':
            disp = True
    return ids


def timed(e, **c):
    t0 = time.time()
    r = e.call(**c)
    return round((time.time() - t0) * 1000, 1), r


def main():
    setup()
    if want('start'):
        lad = fresh_profile('cold')
        RES['start_cold'] = start_screen('start_cold', lad)
        RES['start_warm'] = start_screen('start_warm', lad)
        print('start', RES['start_cold'], RES['start_warm'], flush=True)
    lad = fresh_profile('main')
    e = None
    try:
        if want('open') or ONLY - {'start'}:
            e, RES['open_cold'] = open_map('open_cold', lad)
            print('open cold', {k: v for k, v in RES['open_cold'].items() if k != 'stages'}, flush=True)
            for n, t, d in dur(RES['open_cold']['stages']):
                print(f'   {t:7.2f} s  {d if d is not None else "":>6}  {n}')
            e.stop()
            e, RES['open_warm'] = open_map('open_warm', lad)
            print('open warm', {k: v for k, v in RES['open_warm'].items() if k != 'stages'}, flush=True)
            for n, t, d in dur(RES['open_warm']['stages']):
                print(f'   {t:7.2f} s  {d if d is not None else "":>6}  {n}')
        if e is None:
            return
        if want('idle'):
            e.inp([{'leave': None}] if False else [{'wait': 2}])
            e.perf()
            time.sleep(10)
            RES['idle'] = summary(e.perf())
            print('idle 10 s', RES['idle'], flush=True)
        if want('fly'):
            RES['fly'] = {}
            for tag, place, up, pitch in (('forest', 'camp_b_o0', 0, None), ('hamlet', 'hamlet_street', 0, None), ('above', 'hamlet_o1', 2500, 45)):
                RES['fly'][tag] = fly(e, place, A.fly, f'fly_{tag}_flat', up, pitch)
                print('fly', tag, 'flat', RES['fly'][tag], flush=True)
        if want('sky'):
            e.perf()
            t, _ = timed(e, cmd='env', sky=True)
            time.sleep(4)
            on = e.perf()
            e.call(cmd='env', sky=False)
            time.sleep(2)
            off = e.perf()
            RES['sky'] = {'cmd_ms': t, 'after_on_4s': summary(on), 'after_off_2s': summary(off)}
            print('sky', RES['sky'], flush=True)
        if want('minimap'):
            e.perf()
            t0 = time.time()
            e.call(cmd='minimap', refresh=True)
            dt, m = wait(e, lambda s: (s.get('minimap') or {}).get('ready') and not (s.get('minimap') or {}).get('busy') and not (s.get('minimap') or {}).get('queued'), 120, 0.05)
            RES['minimap'] = {'wall_s': round(time.time() - t0, 2), 'info': m.get('minimap'), 'frames': summary(e.perf())}
            print('minimap', RES['minimap'], flush=True)
        if want('select'):
            # a box over the hamlet catching ~2000 things
            e.call(cmd='teleport', name='hamlet_o1')
            e.frames(5)
            t, r = timed(e, cmd='select', min=[-30000, -30000, -5000], max=[30000, 30000, 5000], exact=True)
            n = e.st()['selection_count']
            e.perf()
            e.frames(60)
            RES['select_all'] = {'cmd_ms': t, 'selected': n, 'frames_after': summary(e.perf())}
            e.call(cmd='select', clear=True)
            print('select', RES['select_all'], flush=True)
        if want('undo'):
            ids = solids(SB + '/edit/rp_widowsfield_a1.vmf', 99)
            e.call(cmd='brush', op='select', ids=ids)
            e.perf()
            t_move, _ = timed(e, cmd='brush', op='move', delta=[0, 0, 16])
            e.frames(30)
            p_move = e.perf()
            t_undo, _ = timed(e, cmd='undo')
            e.frames(30)
            p_undo = e.perf()
            t_redo, _ = timed(e, cmd='redo')
            e.frames(30)
            p_redo = e.perf()
            RES['brushes99'] = {'ids': len(ids), 'move_ms': t_move, 'undo_ms': t_undo, 'redo_ms': t_redo,
                                'max_frame_move': p_move.get('ms_max'), 'max_frame_undo': p_undo.get('ms_max'), 'max_frame_redo': p_redo.get('ms_max')}
            print('99 brushes', RES['brushes99'], flush=True)
            e.call(cmd='undo')
        if want('stroke'):
            # «Рельеф», raise brush: a 90-frame drag over the forest camp seen from above
            e.call(cmd='settings', set={'tour_done': True})
            e.call(cmd='teleport', name='camp_b_o0')
            pos = e.st()['camera']['pos']
            e.call(cmd='camera', pos=[pos[0], pos[1], pos[2] + 600], ang=[70, 0])
            e.call(cmd='tool', name='terrain')
            e.frames(10)
            steps = [{'move': [700, 600]}, {'press': 'left'}] + [{'move': [700 + i * 3, 600 + i % 30]} for i in range(90)] + [{'release': 'left'}, {'wait': 30}]
            e.perf()
            e.inp(steps)
            wait(e, lambda s: s.get('input_pending') == 0, 120, 0.1)
            p = e.perf()
            t_undo, _ = timed(e, cmd='undo')
            e.frames(20)
            RES['stroke'] = {'frames': summary(p), 'undo_ms': t_undo, 'undo_max_frame': e.perf().get('ms_max')}
            e.call(cmd='tool', name='select')
            print('stroke', RES['stroke'], flush=True)
        if want('save'):
            ents = e.call(cmd='list', limit=1)
            first = (ents.get('entities') or ents.get('items') or [None])[0] if isinstance(ents, dict) else (ents[0] if ents else None)
            if first:
                e.call(cmd='move', ids=[first['id']], delta=[0, 0, 8])
            e.perf()
            t, r = timed(e, cmd='save') if False else (0, None)
            try:
                t, r = timed(e, cmd='save')
            except RuntimeError as x:
                r = str(x)
            RES['save'] = {'ms': t, 'max_frame': e.perf().get('ms_max'), 'result': str(r)[:200]}
            print('save', RES['save'], flush=True)
    finally:
        if e:
            e.stop()
    for mode in ('fast', 'baked'):
        if not want('fly_' + mode):
            continue
        e = Ed('fly_' + mode, lad, extra={'WF_LIGHT_MODE': mode})
        try:
            wait(e, lambda s: s.get('loaded'), 600, 0.1)
            dt, s = wait(e, lambda s: not (s.get('light') or {}).get('busy') and (s.get('light') or {}).get('mode', '').endswith(('быстро)', 'запечённый)')), 120, 0.2)
            light = (s.get('light') or {})
            RES['fly_' + mode] = {'light': {k: light.get(k) for k in ('mode', 'status', 'error', 'moons', 'shadow_lights')}}
            for tag, place, up, pitch in (('forest', 'camp_b_o0', 0, None), ('hamlet', 'hamlet_street', 0, None), ('above', 'hamlet_o1', 2500, 45)):
                RES['fly_' + mode][tag] = fly(e, place, A.fly, f'fly_{tag}_{mode}', up, pitch)
                print('fly', tag, mode, RES['fly_' + mode][tag], flush=True)
        finally:
            e.stop()


if __name__ == '__main__':
    try:
        main()
    finally:
        out = A.out or f'{SB}/perf_{time.strftime("%Y%m%d-%H%M%S")}.json'
        with open(out, 'w', encoding='utf-8') as f:
            json.dump(RES, f, ensure_ascii=False, indent=1)
        print('->', out)
