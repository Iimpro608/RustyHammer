"""Shared steps of the lesson checks: pick a lesson on the start screen, aim at world points from a camera set
once through the port, do each step by input and require it to count itself."""
import math, time
from uxlib import Ed, centre

FOV = math.radians(62)


class Lesson:
    def __init__(self, lid):
        self.e = Ed()
        self.id = lid
        self.cam = None
        self.notes = []

    def rects(self):
        return (self.e.ui() or {}).get('rects') or {}

    def wait_mark(self, name, tries=60, frames=6):
        # by the clock: at a high frame rate a frame count is gone before the panel has drawn
        end = time.time() + max(2.0, tries * 0.1)
        while True:
            r = self.rects().get(name)
            if r or time.time() > end:
                return r
            time.sleep(0.1)

    def click(self, name, frames=8):
        r = self.wait_mark(name, tries=20, frames=4)
        # a picker or window is placed only after its first frame: click where it stays put
        end = time.time() + 2.0
        while r and time.time() < end:
            self.e.settle(1)
            r2 = self.rects().get(name)
            if r2 == r:
                break
            r = r2
        if not r:
            self.e.check(False, f'«{name}» on screen')
            return False
        self.e.inp({'move': centre(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
        return True

    def lesson(self):
        return (self.e.ui() or {}).get('lesson') or {}

    def start(self, cam_pos, cam_ang):
        e = self.e
        e.settle(20)
        e.check(self.click('start:lessons', frames=10), 'start screen has «Обучение»')
        e.check(self.click(f'lesson:pick:{self.id}', frames=10), f'the {self.id} lesson is on the picker')
        for _ in range(600):
            if e.call(cmd='status').get('loaded') and self.lesson():
                break
            time.sleep(0.5)
        e.settle(30)
        if e.ui().get('tour') is not None:
            e.inp({'key': 'Escape'}, frames=6)
        e.check(self.lesson().get('id') == self.id and self.lesson().get('step') == 0, f'the lesson starts at step 1 ({self.lesson()})')
        e.call(cmd='camera', pos=cam_pos, ang=cam_ang)
        e.settle(20)
        self.cam = e.call(cmd='camera')
        e.shot('lesson_start')

    def view(self):
        u = self.e.ui()
        # already in window pixels
        return list(u['view_rect'])

    def px(self, p):
        """Window point of a world point for the camera set at the start."""
        pos, (pitch, yaw) = self.cam['pos'], self.cam['ang']
        pr, yr = math.radians(pitch), math.radians(yaw)
        f = (math.cos(pr) * math.cos(yr), math.cos(pr) * math.sin(yr), -math.sin(pr))
        r = (math.sin(yr), -math.cos(yr), 0.0)
        up = (r[1] * f[2] - r[2] * f[1], r[2] * f[0] - r[0] * f[2], r[0] * f[1] - r[1] * f[0])
        d = [p[i] - pos[i] for i in range(3)]
        xc, yc, zc = (sum(d[i] * v[i] for i in range(3)) for v in (r, up, f))
        v = self.view()
        w, h = v[2] - v[0], v[3] - v[1]
        t = math.tan(FOV / 2)
        nx, ny = xc / (zc * t * (w / h)), yc / (zc * t)
        return [v[0] + (nx + 1) / 2 * w, v[1] + (1 - ny) / 2 * h]

    def drag(self, a, b, frames=20):
        self.e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 3}, {'release': 'left'}, frames=10)

    def stroke(self, pts, per=6, hold=0):
        """A held-button brush stroke through world points, moved in small steps; hold ms of wall time with the
        button down at each point (raise and lower work by time)."""
        q = [self.px(p) for p in pts]
        ev = [{'move': q[0]}, {'wait': 3}, {'press': 'left'}] + ([{'sleep': hold}] if hold else [])
        for a, b in zip(q, q[1:]):
            ev += [{'move': [a[0] + (b[0] - a[0]) * k / per, a[1] + (b[1] - a[1]) * k / per]} for k in range(1, per + 1)]
            ev.append({'sleep': hold} if hold else {'wait': 2})
        ev += [{'wait': 3}, {'release': 'left'}]
        self.e.inp(*ev, frames=10)

    def tap(self, p):
        self.e.inp({'move': p}, {'wait': 4}, {'move': [p[0] + 1, p[1]]}, {'wait': 2}, {'click': 'left'}, frames=10)

    def done(self, k, what, wait=40):
        e = self.e
        for _ in range(wait):
            ls = self.lesson()
            if not ls or (ls.get('step') or 0) > k:
                e.check(True, f'step {k + 1} counts itself: {what}')
                return True
            e.settle(10)
        e.check(False, f'step {k + 1} counts itself: {what} (still on {self.lesson().get("step")})')
        e.shot(f'lesson_stuck_{k + 1}')
        self.click('lesson:skip', frames=10)
        return False

    def save_and_build(self, k_save):
        e = self.e
        e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
        e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
        self.done(k_save, 'saved', wait=80)
        self.click('tool:Собрать', frames=10)
        self.click('build:mode:draft', frames=4)
        self.click('build:go', frames=10)
        job = {}
        for _ in range(900):
            job = e.call(cmd='compile', op='status').get('job') or {}
            if job and not job.get('running', True):
                break
            time.sleep(1)
        print('build:', {x: job.get(x) for x in ('mode', 'exit', 'why')})
        e.check(job.get('exit') == 0, f'the lesson map builds ({job.get("exit")})')
        self.done(k_save + 1, 'built', wait=20)
        e.shot('lesson_done')

    def finish(self):
        for x in self.notes:
            print('NOTE', x)
        return 1 if self.e.done() else 0
