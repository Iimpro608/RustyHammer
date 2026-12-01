"""Frame cost on an empty new map, still and while turning the camera with the right button held.

A new map has nothing to draw, so a frame should cost little; it used to cost 15-20 ms on the CPU (55 fps) while
the big Widows Field map ran at 200, because the build setup was looked up on disk every frame. Frames are drawn
continuously with vsync off, so the median frame time is what a frame costs.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python fps_newmap.py [max median ms, default 10]
"""
import sys, time

import fixlib as F
from fixlib import check

LIMIT = float(sys.argv[1]) if len(sys.argv) > 1 else 10.0


def main():
    exe = F.setup({'vsync': False, 'fps_limit': 0, 'background_fps': 0})
    e = F.Ed(exe, 'fps_newmap', extra_env={'WF_CONTINUOUS': '1', 'WF_WINDOW': '1920x1080'})
    try:
        e.new_map('fps')
        F.until(lambda: (e.status().get('catalog') or {}).get('ready'), 180, 1)
        e.call(cmd='camera', pos=[-900, -900, 300], ang=[18, 45])
        e.inp({'move': [960, 560]}, {'wait': 20})
        time.sleep(1)
        e.call(cmd='perf', reset=True)
        time.sleep(5)
        still = e.call(cmd='perf', reset=True)
        e.inp({'move': [960, 560]}, {'wait': 2}, {'press': 'right'}, {'wait': 2})
        e.call(cmd='perf', reset=True)
        t0 = time.time()
        k = 0
        while time.time() - t0 < 5:
            e.inp({'drag': {'to': [960 + (300 if k % 2 == 0 else -300), 560], 'frames': 30}}, frames=1)
            k += 1
        turn = e.call(cmd='perf', reset=True)
        e.inp({'release': 'right'}, {'wait': 3})
        e.shot('view')
        for name, p in (('still', still), ('turning', turn)):
            check(p['ms_p50'] is not None and p['ms_p50'] < LIMIT,
                  f'{name}: median frame {p["ms_p50"]} ms (under {LIMIT}), {p["fps"]} fps, worst {p["ms_max"]} ms, {p["frames"]} frames')
    finally:
        e.stop()
    F.finish()


if __name__ == '__main__':
    main()
