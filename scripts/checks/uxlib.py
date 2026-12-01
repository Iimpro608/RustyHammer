"""Shared client for the UI checks: the control port, real-event input, window shots.

Every check drives the editor through `input` (the same messages a mouse and keyboard send);
other port commands only set the scene up.
"""
import json, math, os, socket, sys, time

import ownport

PORT = int(os.environ.get('WF_PORT', '27760'))
SHOTS = os.environ.get('WF_SHOTS', '.')
TAG = os.environ.get('WF_TAG', 's100')


class Ed:
    def __init__(self, port=PORT):
        # the launcher names the stderr of the editor it started; only that editor is driven
        err = os.environ.get('WF_EDITOR_ERR')
        if not err:
            raise SystemExit('FAIL WF_EDITOR_ERR is not set: the launcher must name the stderr file of the editor it started')
        t0 = time.time()
        try:
            while not ownport.held(port, err):
                if time.time() - t0 > 180:
                    raise SystemExit(f'FAIL the editor writing {err} never said it holds port {port}')
                time.sleep(0.2)
        except ownport.Taken as e:
            raise SystemExit(f'FAIL {e}; not driving whatever holds it')
        for _ in range(120):
            try:
                self.sock = socket.create_connection(('127.0.0.1', port))
                break
            except OSError:
                time.sleep(1)
        else:
            raise SystemExit(f'FAIL no editor answers on port {port} after 120 s (started with --control {port}?)')
        self.f = self.sock.makefile('rwb')
        self.n = 0
        self.fails = []
        self.zoom = 1.0

    def call(self, **cmd):
        self.n += 1
        cmd['id'] = self.n
        self.f.write((json.dumps(cmd, ensure_ascii=False) + '\n').encode())
        self.f.flush()
        r = json.loads(self.f.readline())
        if not r['ok']:
            raise RuntimeError(f"{cmd.get('cmd')}: {r['error']}")
        return r['result']

    def try_call(self, **cmd):
        try:
            return self.call(**cmd)
        except RuntimeError as e:
            return {'error': str(e)}

    def wait_loaded(self):
        for _ in range(600):
            s = self.call(cmd='status')
            if s.get('loaded') or s.get('state') == 'ready':
                # the guided tour opens by itself on a first start
                for _ in range(20):
                    self.settle(3)
                    if self.ui().get('tour') is not None:
                        self.call(cmd='ui', tour=-1)
                        self.settle(3)
                        break
                return s
            time.sleep(0.5)
        raise RuntimeError('map did not load')

    def check(self, c, msg):
        print(('ok   ' if c else 'FAIL ') + msg, flush=True)
        if not c:
            self.fails.append(msg)
        return c

    def settle(self, frames=3):
        while self.call(cmd='status')['input_pending']:
            time.sleep(0.02)
        self.call(cmd='input', steps=[{'wait': frames}])
        while self.call(cmd='status')['input_pending']:
            time.sleep(0.02)

    def inp(self, *steps, frames=3):
        self.call(cmd='input', steps=list(steps))
        self.settle(frames)

    def ui(self):
        return self.call(cmd='ui')

    def shot(self, name):
        p = f'{SHOTS}/{TAG}_{name}.png'
        self.call(cmd='window_shot', path=p)
        return p

    def ent(self, i):
        e = self.call(cmd='list', query=str(i), limit=5)['entities']
        return next((x for x in e if x['id'] == i), None)

    def status(self):
        return self.call(cmd='status')

    def key(self, k, frames=3):
        self.inp({'key': k}, frames=frames)

    def click(self, at, button='left', frames=4):
        self.inp({'move': at}, {'wait': 2}, {'click': button}, frames=frames)

    def rclick(self, at, frames=5):
        self.inp({'move': at}, {'wait': 2}, {'press': 'right'}, {'wait': 2}, {'release': 'right'}, frames=frames)

    def drag(self, a, b, frames=12, button='left'):
        self.inp({'move': a}, {'wait': 2}, {'press': button}, {'wait': 1}, {'drag': {'to': b, 'frames': frames}}, {'wait': 2}, {'release': button}, frames=4)

    def reset_input(self):
        self.inp({'key_up': 'Shift'}, {'key_up': 'Control'}, {'key_up': 'Alt'}, {'release': 'left'}, {'release': 'right'}, frames=2)

    def mark(self, name, timeout=2.0):
        """A named interface area in window pixels, (x0, y0, x1, y1) or None, once it stays put from one frame to
        the next. A window, menu or popup is placed only after its first frame (a menu near the edge is pushed
        back inside), so a click at its first rect lands on whatever was under it. Something that keeps moving
        past `timeout` s is returned where it was last."""
        r = self.ui().get('rects', {}).get(name)
        end = time.time() + timeout
        while r is not None:
            self.settle(1)
            r2 = self.ui().get('rects', {}).get(name)
            if r2 is None or r2 == r or time.time() > end:
                return r2
            r = r2
        return None

    def reach(self, name, area='build:view', tries=30):
        """The rect of a control once it is whole inside the scrolling `area` (the rect the area shows) and the
        window, scrolling the area with the wheel to bring it there; None when it cannot be brought into sight.
        Marks are not clipped, so a control below the fold has a rect a click would miss."""
        def inside(r, v):
            return v[0] - 1 <= r[0] and r[2] <= v[2] + 1 and v[1] - 1 <= r[1] and r[3] <= v[3] + 1
        for _ in range(tries):
            u = self.ui() or {}
            rs = u.get('rects') or {}
            r, v = rs.get(name), rs.get(area)
            if r is None:
                return None
            if v is None:
                return r
            win = u.get('window_size') or u.get('window')
            if inside(r, v) and (not win or (r[2] <= win[0] and r[3] <= win[1])):
                return self.mark(name)
            # below the visible part: scroll down; above it: up
            down = r[3] > v[3]
            self.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 2}, {'wheel': -2 if down else 2}, frames=4)
        return None

    def reach(self, name, area='build:view', tries=30):
        """The rect of a control once it is whole inside the scrolling `area` (the rect the area shows) and the
        window, scrolling the area with the wheel to bring it there; None when it cannot be brought into sight.
        Marks are not clipped, so a control below the fold has a rect a click would miss."""
        def inside(r, v):
            return v[0] - 1 <= r[0] and r[2] <= v[2] + 1 and v[1] - 1 <= r[1] and r[3] <= v[3] + 1
        for _ in range(tries):
            u = self.ui() or {}
            rs = u.get('rects') or {}
            r, v = rs.get(name), rs.get(area)
            if r is None:
                return None
            if v is None:
                return r
            win = u.get('window_size') or u.get('window')
            if inside(r, v) and (not win or (r[2] <= win[0] and r[3] <= win[1])):
                return self.mark(name)
            # below the visible part: scroll down; above it: up
            down = r[3] > v[3]
            self.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 2}, {'wheel': -2 if down else 2}, frames=4)
        return None

    def done(self):
        print('FAILS:', len(self.fails))
        for f in self.fails:
            print('  -', f)
        return len(self.fails)


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def lerp(a, b, t):
    return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]


def dist(a, b):
    return math.hypot(a[0] - b[0], a[1] - b[1])


def new_map(e, name):
    """A small empty map of its own beside the shots, made from the start screen; returns its folder."""
    d = os.path.join(os.path.dirname(os.path.abspath(SHOTS)), 'maps', f'{name}_{TAG}').replace('\\', '/')
    e.call(cmd='new_map', name=name, size='small', ground='grass', time='day', dir=d, force=True)
    end = time.time() + 300
    while time.time() < end:
        s = e.call(cmd='status')
        if s.get('loaded') or s.get('state') == 'ready':
            return d
        time.sleep(0.5)
    raise RuntimeError('the new map did not load')


def until(f, secs=8.0):
    """Polls f by the clock; its last value."""
    end = time.time() + secs
    while True:
        v = f()
        if v or time.time() > end:
            return v
        time.sleep(0.1)


def png_size(path):
    import struct
    with open(path, 'rb') as f:
        return struct.unpack_from('>II', f.read(24), 16)
