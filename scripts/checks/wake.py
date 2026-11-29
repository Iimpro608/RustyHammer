"""The sleeping editor wakes on input and the first input after a sleep does its job.

Two halves:
- wake: window messages posted to the editor's own hidden window take winit's real path. After a
  mouse move or a resize a frame must follow at once instead of at the next idle tick. Presses, keys
  and focus are only printed: posted to a hidden window they arrive at the tick, while a real device
  also sends raw input, which wakes the focused editor by itself. The cursor and desktop are not touched.
- first input: after each sleep, scripted input (the `input` command) hovers a marker, clicks it,
  hovers a catalogue tile until its tooltip shows, takes the tile and places it. Each must work on
  the first try. A hidden window gets WM_MOUSELEAVE at once (the real cursor is elsewhere), so hover
  and clicks through window messages lose the pointer; scripted input stands in for them.

Frames are matched to input by the wall-clock stamps in `perf`.
usage: wake.py [--exe EXE] [--sb DIR] [--port N] [--vmf VMF]   (same sandbox as perf.py)

File drop is not covered: winit takes drops through OLE (IDropTarget), which messages cannot reach.
"""
import ctypes
import ctypes.wintypes as wt
import json
import sys
import time

sys.argv = [sys.argv[0], '--only', 'none', *sys.argv[1:]]
import perf as P

U = ctypes.windll.user32
WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP = 0x200, 0x201, 0x202, 0x204, 0x205
WM_KEYDOWN, WM_KEYUP = 0x100, 0x101
WM_SETFOCUS, WM_KILLFOCUS = 0x0007, 0x0008
SWP_NOMOVE, SWP_NOZORDER, SWP_NOACTIVATE = 0x2, 0x4, 0x10
# a woken frame comes within a few ms; a missed wake
# waits for the idle tick, 250 ms in front and 1 s behind
WAKE_MS = 30
FAILS = []


def hwnd_of(pid):
    found = []

    @ctypes.WINFUNCTYPE(wt.BOOL, wt.HWND, wt.LPARAM)
    def cb(h, _):
        p = wt.DWORD()
        U.GetWindowThreadProcessId(h, ctypes.byref(p))
        r = wt.RECT()
        if p.value == pid and U.GetClientRect(h, ctypes.byref(r)) and r.right > 200:
            found.append(h)
        return True

    U.EnumWindows(cb, 0)
    return found[0] if found else None


def lp(x, y):
    return (int(y) << 16) | (int(x) & 0xFFFF)


def now_ms():
    return time.time() * 1000.0


def check(ok, msg):
    print(('ok   ' if ok else 'FAIL ') + msg, flush=True)
    if not ok:
        FAILS.append(msg)


class Rig:
    def __init__(self, e):
        self.e = e
        self.h = hwnd_of(e.proc.pid)
        if not self.h:
            raise RuntimeError('no editor window')

    def post(self, msg, wp=0, lpar=0):
        U.PostMessageW(self.h, msg, wp, lpar)

    def asleep(self):
        # past the 0.4 s afterglow nothing draws until something asks
        time.sleep(1.6)

    def frames_after(self, t0, settle=0.4):
        time.sleep(settle)
        p = self.e.call(cmd='perf', reset=False)
        return [round(s - t0) for s in p['frame_at_ms'] if s >= t0], p

    def wake(self, name, act, tries=3, info=False):
        worst = 0.0
        for _ in range(tries):
            self.asleep()
            t0 = now_ms()
            act()
            later, _ = self.frames_after(t0)
            worst = max(worst, later[0] if later else 1e9)
        msg = f'wake on {name}: first frame {worst:.0f} ms after it (worst of {tries})'
        if info:
            print('info ' + msg, flush=True)
        else:
            check(worst < WAKE_MS, msg)
        return worst

    def script(self, *steps):
        """Scripted input after a sleep; returns once it has run."""
        self.asleep()
        self.e.call(cmd='input', steps=list(steps))
        while self.e.st()['input_pending']:
            time.sleep(0.02)
        time.sleep(0.15)


def main():
    P.setup()
    e = P.Ed('wake', P.SB + '/lad_main')
    res = {}
    try:
        P.wait(e, lambda s: s.get('loaded'), 600, 0.2)
        P.wait(e, lambda s: (s.get('catalog') or {}).get('ready') and not s.get('busy') and not (s.get('light') or {}).get('busy'), 600, 0.5)
        e.call(cmd='settings', set={'tour_done': True})
        e.call(cmd='teleport', name='hamlet_street')
        e.call(cmd='tool', name='select')
        r = Rig(e)
        ui = e.call(cmd='ui')
        vr = ui['view_rect']
        mid = ((vr[0] + vr[2]) / 2, (vr[1] + vr[3]) / 2)
        at = lp(mid[0], mid[1])

        res['wake_move'] = r.wake('mouse move', lambda: r.post(WM_MOUSEMOVE, 0, lp(mid[0] + 7, mid[1] + 3)))
        r.post(WM_LBUTTONDOWN, 1, at)
        res['wake_button_up'] = r.wake('mouse button release', lambda: r.post(WM_LBUTTONUP, 0, at), tries=1, info=True)
        res['wake_press'] = r.wake('mouse press', lambda: r.post(WM_LBUTTONDOWN, 1, at), info=True)
        r.post(WM_LBUTTONUP, 0, at)
        res['wake_rclick'] = r.wake('right click', lambda: (r.post(WM_RBUTTONDOWN, 2, at), r.post(WM_RBUTTONUP, 0, at)), info=True)
        e.call(cmd='input', steps=[{'key': 'Escape'}])
        # F13: bound to nothing
        res['wake_key'] = r.wake('key', lambda: (r.post(WM_KEYDOWN, 0x7C, 1 | (0x64 << 16)), r.post(WM_KEYUP, 0x7C, 1 | (0x64 << 16) | (3 << 30))), info=True)
        e.call(cmd='select', clear=True)

        # first hover and first click after a sleep
        ui = e.call(cmd='ui')
        mk = [m for m in ui['markers'] if vr[0] + 40 < m[1] < vr[2] - 40 and vr[1] + 40 < m[2] < vr[3] - 40]
        check(bool(mk), f'markers in view: {len(mk)}')
        if mk:
            mid_, x, y = mk[0][0], mk[0][1], mk[0][2]
            r.script({'move': [x, y]})
            hov = e.call(cmd='ui')['hover_ids']
            check(mid_ in hov, f'first hover after a sleep shows marker {mid_}: {hov[:4]}')
            r.script({'click': 'left'})
            sel = e.st().get('selection') or []
            check(mid_ in sel, f'first click after a sleep selects {mid_}: {sel[:4]}')
            e.call(cmd='select', clear=True)

        # catalogue: the tooltip shows by itself after the hover delay, then take a tile and place it
        e.call(cmd='ui', panel='browser', source='catalog', view='small')
        e.frames(10)
        rects = e.call(cmd='ui')['rects']
        tiles = sorted((k for k in rects if k.startswith('cat:')), key=lambda k: int(k[4:]))
        check(bool(tiles), f'catalogue tiles marked: {len(tiles)}')
        if tiles:
            t = rects[tiles[0]]
            tx, ty = (t[0] + t[2]) / 2, (t[1] + t[3]) / 2
            r.script({'move': [tx - 40, ty]})
            e.perf()
            r.script({'move': [tx, ty]})
            time.sleep(1.2)
            p = e.call(cmd='perf', reset=False)
            asked = dict((k, n) for k, n in p['awake']).get('egui asked', 0)
            tip = 'tip:model' in e.call(cmd='ui')['rects']
            check(tip, 'tooltip on a catalogue tile')
            check(asked > 0, f'the tooltip frame was asked for by the interface itself: awake {p["awake"]}')

            before = e.st()['counts']['point_entities']
            r.script({'click': 'left'})
            tool = e.call(cmd='ui')['tool']
            check(tool.startswith('Place'), f'first click on a tile takes the place tool: {tool[:50]}')
            r.script({'move': [mid[0], mid[1] + 40]}, {'wait': 2})
            ghost = e.call(cmd='ui')['pointer']
            check(ghost is not None, f'cursor in the view with the model: {ghost}')
            r.script({'click': 'left'})
            after = e.st()['counts']['point_entities']
            check(after == before + 1, f'first click in the view places one: {before} -> {after}')
            e.call(cmd='input', steps=[{'key': 'Escape'}])

        # resize
        def resize(w, h):
            U.SetWindowPos(r.h, 0, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)

        c = wt.RECT()
        U.GetWindowRect(r.h, ctypes.byref(c))
        res['wake_resize'] = r.wake('resize', lambda: resize(1300, 760), tries=1)
        time.sleep(0.3)
        vr2 = e.call(cmd='ui')['view_rect']
        check(vr2 != vr, f'view follows the new size: {vr} -> {vr2}')
        resize(c.right - c.left, c.bottom - c.top)

        # alt-tab: behind, then back in front draws at once, so no stale frame stays on screen
        r.post(WM_KILLFOCUS)
        time.sleep(0.3)
        res['wake_focus'] = r.wake('focus back (alt-tab)', lambda: r.post(WM_SETFOCUS), tries=1, info=True)
        r.post(WM_KILLFOCUS)
        r.asleep()
        e.perf()
        time.sleep(3)
        p = e.perf()
        # idle ticks: 4 a second in front
        check(p['frames'] <= 14, f"asleep again after the checks: {p['frames']} frames in {p['seconds']} s, awake {p['awake']}")
    finally:
        e.stop()
    json.dump({'res': res, 'fails': FAILS}, open(P.SB + '/wake.json', 'w'), indent=1, default=str)
    print('FAILS:', len(FAILS))
    return len(FAILS)


if __name__ == '__main__':
    sys.exit(1 if main() else 0)
