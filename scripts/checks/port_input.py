"""A check's editor takes input only from its port: started through ownport it says so in `status`, comes up
without taking focus, still follows the port's own input, and a minimised window shows itself again without
being activated, so its shot is never 1×1. Started with WF_CHECK_INPUT_ONLY=0 it says it is off.

The window is minimised by this check through the system call on the editor's own window, the way a click on
its title bar button would; the cursor and the screen are not touched.

usage: port_input.py                      sandbox sbportin, ports 27930–27939"""
import ctypes, os, shutil, subprocess, sys, time
from ctypes import wintypes

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import nmlib
from nmlib import Ed, check, finish
from PIL import Image

nmlib.W = nmlib.SB + '/sbportin'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wfportin.exe'
nmlib.PORTS = range(27930, 27940)
shutil.rmtree(nmlib.W, ignore_errors=True)
nmlib.install_copy(os.environ.get('WF_EXE', nmlib.SB + '/mergetarget/release/rusty-hammer.exe'))
open(nmlib.W + '/settings.json', 'w').write('{"tour_done": true}')
os.makedirs(nmlib.W + '/lad/RustyHammer', exist_ok=True)
open(nmlib.W + '/lad/RustyHammer/help_seen', 'w').write('1')


class _Shown:
    """A visible window: what a stray click could reach."""
    def __getattr__(self, k):
        return getattr(subprocess, k)

    @staticmethod
    def Popen(a, *x, **kw):
        return subprocess.Popen([v for v in a if v != '--hidden'], *x, **kw)


nmlib.subprocess = _Shown()
user32 = ctypes.WinDLL('user32', use_last_error=True)
SW_SHOWMINNOACTIVE = 7


def window_of(pid):
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        p = wintypes.DWORD()
        user32.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid and user32.IsWindowVisible(h):
            found.append(h)
        return True
    user32.EnumWindows(each, 0)
    return found[0] if found else None


def shot_size(e, name):
    return Image.open(e.shot(name)).size


e = Ed('pin', {'WF_SOUND_VOLUME': '0'})
try:
    t0 = time.time()
    while not e.call(cmd='status').get('loaded') and time.time() - t0 < 120:
        time.sleep(0.5)
    e.settle(20)
    st = e.call(cmd='status')
    check(st.get('port_only_input') is True, f'started through ownport: input from the port only ({st.get("port_only_input")})')
    w = e.call(cmd='perf').get('window') or {}
    check(w.get('visible') is True and w.get('focused') is False, f'the window is shown and did not take focus ({w})')
    e.inp({'move': [420, 310]}, frames=6)
    p = e.call(cmd='status').get('pointer')
    check(p is not None and abs(p[0] - 420) < 1 and abs(p[1] - 310) < 1, f'the port moves the pointer: {p}')
    size = shot_size(e, 'start')
    check(size[0] > 600 and size[1] > 400, f'the shot is the window: {size}')
    h = window_of(e.proc.pid)
    check(h is not None, 'the editor has its window')
    if h:
        # posted: a sent one would wait on the editor's message loop
        user32.ShowWindowAsync(h, SW_SHOWMINNOACTIVE)
        time.sleep(0.5)
        t0 = time.time()
        while user32.IsIconic(h) and time.time() - t0 < 10:
            time.sleep(0.2)
        check(not user32.IsIconic(h), f'minimised, it is shown again by itself in {time.time() - t0:.1f} s')
        e.settle(10)
        size = shot_size(e, 'after_min')
        check(size[0] > 600 and size[1] > 400, f'and its shot is the window again: {size}')
        w = e.call(cmd='perf').get('window') or {}
        check(w.get('focused') is False, f'without taking focus ({w})')
finally:
    e.stop()

e = Ed('pin_off', {'WF_SOUND_VOLUME': '0', 'WF_CHECK_INPUT_ONLY': '0'})
try:
    st = e.call(cmd='status')
    check(st.get('port_only_input') is False, f'with WF_CHECK_INPUT_ONLY=0 it takes the system input too ({st.get("port_only_input")})')
finally:
    e.stop()
if not nmlib.FAILS:
    shutil.rmtree(nmlib.W + '/maps', ignore_errors=True)
finish()
