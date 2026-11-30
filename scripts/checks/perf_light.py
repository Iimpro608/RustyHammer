"""Where the fast game light spends a frame in the forest: each shadow quality, still and flying, with GPU time
per render pass (WF_GPU_TIMES=1) and the editor's own CPU time per frame.

The window is shown (no --hidden): a hidden, covered or minimised window, or a switched-off screen, is paced
by the system to a few frames a second. Frame times count only when `perf` reports the window not occluded
and the rate is well above that pacing; GPU pass times and CPU per frame do not depend on it.
Sandbox as light_matrix.py (WF_SB / WF_PORT / WF_EXE). Writes <WF_SB>/perf_light.json."""
import json, os, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ['WF_GPU_TIMES'] = '1'
import sb8lib


class _Shown:
    """subprocess for sb8lib without --hidden."""
    def __getattr__(self, k):
        return getattr(subprocess, k)

    @staticmethod
    def Popen(args, *a, **kw):
        return subprocess.Popen([x for x in args if x != '--hidden'], *a, **kw)


sb8lib.subprocess = _Shown()
import light_matrix as lm

SHOTS = 'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build/shots.json'
PLACES = (os.environ.get('WF_PLACES') or 'wood_0,wood_1,wood_2,wood_3,camp_b_fire,camp_e_gate,hamlet_street,fort_yard').split(',')
FLY_S = 3.0


def passes(p):
    out = {}
    for name, v in p.get('gpu_ms') or []:
        out[name.replace('render/', '')] = v
    return out


def measure(e, label, cam):
    e.call(cmd='camera', **cam)
    e.settle(20)
    time.sleep(2.0)
    e.call(cmd='perf', reset=True)
    v = e.call(cmd='ui')['view_rect']
    mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
    # right button and W: a flight forward, frames keep coming
    e.call(cmd='input', steps=[{'move': mid}, {'press': 'right'}, {'key_down': 'w'}, {'wait': 2}])
    time.sleep(FLY_S)
    p = e.call(cmd='perf', reset=True)
    e.call(cmd='input', steps=[{'key_up': 'w'}, {'release': 'right'}, {'wait': 3}])
    st = e.call(cmd='status')
    frames = max(p.get('frames') or 1, 1)
    cpu_ms = (p.get('cpu_core_pct') or 0) / 100.0 * (p.get('seconds') or 0) * 1000.0 / frames
    win = p.get('window') or {}
    paced = win.get('occluded') or (p.get('fps') or 0) < 8
    r = {
        'label': label, 'fps': p.get('fps'), 'ms_p50': p.get('ms_p50'), 'ms_p99': p.get('ms_p99'), 'frames': p.get('frames'),
        'cpu_ms_per_frame': round(cpu_ms, 2), 'window': win, 'frame_times_valid': not paced,
        'shadow_lights': (st.get('light') or {}).get('shadow_lights'), 'shadow_cap': (st.get('light') or {}).get('shadow_cap'),
        'gpu': {k: v for k, v in passes(p).items() if v >= 0.05},
    }
    print(json.dumps(r, ensure_ascii=False), flush=True)
    return r


def main():
    r = lm.Run('perf_light')
    e = r.e
    out = []
    try:
        shots = {s['name']: s for s in json.load(open(SHOTS, encoding='utf-8'))}
        r.mode(1)
        r.settle()
        for q in [int(x) for x in (os.environ.get('WF_QUALITIES') or '3,0').split(',')]:
            r.quality(q)
            r.settle()
            for name in PLACES:
                s = shots[name]
                out.append(measure(e, f'{name} q{q}', dict(pos=s['position'], ang=s['angles'][:2])))
    finally:
        # a clean exit, so a --features trace build writes its trace file
        e.try_call(cmd='quit')
        try:
            e.proc.wait(60)
        except subprocess.TimeoutExpired:
            pass
        e.stop()
        json.dump(out, open(sb8lib.W + '/perf_light.json', 'w', encoding='utf-8'), ensure_ascii=False, indent=1)


main()
