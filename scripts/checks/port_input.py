"""A check's editor takes input only from its port: started through ownport it says so in `status` and in its
window title, comes up without taking focus, still follows the port's own input, egui takes it for the window
in front (a text field typed into from the port holds the caret), and a minimised window shows itself again
without being activated, so its shot is never 1×1. The system's close request ends it. Started with
WF_CHECK_INPUT_ONLY=0 it says it is off; with the flag but no control port the title stays the plain one. An
editor whose check is gone ends itself: its parent process gone, or no port client for a minute.

The window is minimised by this check through the system call on the editor's own window, the way a click on
its title bar button would; the cursor and the screen are not touched.

usage: port_input.py                      sandbox sbportin, ports 27930–27939"""
import ctypes, os, shutil, subprocess, sys, time
from ctypes import wintypes

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import nmlib
import ownport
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
WM_CLOSE = 0x0010
MARK = 'проверка, мышь и клавиатура отключены'


def window_of(pid, shown=True):
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(h, _):
        p = wintypes.DWORD()
        user32.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid and (user32.IsWindowVisible(h) or not shown) and title_of(h).startswith('Rusty Hammer'):
            found.append(h)
        return True
    user32.EnumWindows(each, 0)
    return found[0] if found else None


def title_of(h):
    b = ctypes.create_unicode_buffer(512)
    user32.GetWindowTextW(h, b, 512)
    return b.value


def ended(proc, timeout):
    t0 = time.time()
    while proc.poll() is None and time.time() - t0 < timeout:
        time.sleep(0.2)
    return proc.poll() is not None, time.time() - t0


def settled(e, name):
    try:
        return e.wait_rect(name)
    except RuntimeError:
        return None


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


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
        n0 = e.call(cmd='status').get('restored_from_minimised')
        # posted: a sent one would wait on the editor's message loop; the state is read at once, before the
        # editor's next frame could undo it
        user32.ShowWindowAsync(h, SW_SHOWMINNOACTIVE)
        t0 = time.time()
        seen = False
        while not seen and time.time() - t0 < 2:
            seen = bool(user32.IsIconic(h))
        t0 = time.time()
        while user32.IsIconic(h) and time.time() - t0 < 10:
            time.sleep(0.05)
        n1 = e.call(cmd='status').get('restored_from_minimised')
        check(seen, f'the system shows the window minimised right after the call ({seen})')
        check(n0 is not None and n1 is not None and n1 > n0, f'the editor saw itself minimised and showed itself again ({n0} -> {n1})')
        check(not user32.IsIconic(h), f'and it is shown in {time.time() - t0:.1f} s')
        e.settle(10)
        size = shot_size(e, 'after_min')
        check(size[0] > 600 and size[1] > 400, f'and its shot is the window again: {size}')
        w = e.call(cmd='perf').get('window') or {}
        check(w.get('focused') is False, f'without taking focus ({w})')
        check(MARK in title_of(h), f'the title says it is a check window: «{title_of(h)}»')
    # a text field typed into from the port: the caret is there, as under a hand
    r = settled(e, 'start:new')
    check(r is not None, f'the start screen offers «Новая карта…» ({r})')
    if r:
        e.inp({'click_at': centre(r)}, frames=8)
        f = settled(e, 'newmap:name')
        check(f is not None, f'and its form has the name field ({f})')
        if f:
            e.inp({'click_at': centre(f)}, frames=6)
            e.inp({'key_down': 'Control'}, {'key': 'A'}, {'key_up': 'Control'}, {'text': 'проба'}, frames=6)
            u = e.ui() or {}
            check(u.get('egui_focused') is True and u.get('caret') is True and u.get('typing') is True,
                  f'the field holds the caret and the keys, in a window egui takes as in front (focused {u.get("egui_focused")}, caret {u.get("caret")}, typing {u.get("typing")})')
            w = e.call(cmd='perf').get('window') or {}
            check(w.get('focused') is False, f'the system window is still not focused ({w})')
    # the close button, as the system sends it from the title bar
    if h:
        user32.PostMessageW(h, WM_CLOSE, 0, 0)
        gone, dt = ended(e.proc, 20)
        check(gone, f'the system close request ends the check editor ({dt:.1f} s, exit {e.proc.poll()})')
finally:
    e.stop()

e = Ed('pin_off', {'WF_SOUND_VOLUME': '0', 'WF_CHECK_INPUT_ONLY': '0'})
try:
    st = e.call(cmd='status')
    check(st.get('port_only_input') is False, f'with WF_CHECK_INPUT_ONLY=0 it takes the system input too ({st.get("port_only_input")})')
finally:
    e.stop()
# the flag inherited by an editor started without a port: an ordinary window, input from the system
err = nmlib.W + '/pin_noport.err'
proc = ownport.start(lambda: subprocess.Popen([nmlib.EXE, '--hidden', '--start'], env=nmlib.env({'WF_SOUND_VOLUME': '0', 'WF_CHECK_INPUT_ONLY': '1'}),
                                              stdout=open(nmlib.W + '/pin_noport.log', 'w'), stderr=open(err, 'w'), creationflags=0x4000), 'pin_noport')
try:
    t0 = time.time()
    h = None
    while h is None and proc.poll() is None and time.time() - t0 < 90:
        h = window_of(proc.pid, shown=False)
        time.sleep(0.5)
    time.sleep(2)
    t = title_of(h) if h else None
    check(t is not None and MARK not in t, f'with the flag but no port the window is the ordinary one: «{t}»')
finally:
    proc.kill()
    proc.wait(30)

# its check gone, the editor ends itself
holder = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(600)'])
e = Ed('pin_parent', {'WF_SOUND_VOLUME': '0', 'WF_CHECK_PARENT': str(holder.pid)})
try:
    check(e.call(cmd='status').get('port_only_input') is True, 'an editor watching the process that started it')
    holder.kill()
    holder.wait(10)
    gone, dt = ended(e.proc, 20)
    check(gone, f'ends itself once that process is gone ({dt:.1f} s, exit {e.proc.poll()})')
finally:
    holder.kill()
    e.stop()
e = Ed('pin_idle', {'WF_SOUND_VOLUME': '0'})
try:
    e.call(cmd='status')
    e.f.close()
    e.sock.close()
    gone, dt = ended(e.proc, 90)
    check(gone and dt > 40, f'and once no client has been on its port for a minute ({dt:.0f} s after the last one left, exit {e.proc.poll()})')
finally:
    e.stop()
if not nmlib.FAILS:
    shutil.rmtree(nmlib.W + '/maps', ignore_errors=True)
finish()
