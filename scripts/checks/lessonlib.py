"""Shared steps of the lesson checks: pick a lesson on the start screen, aim at world points from a camera set
once through the port, do each step by input and require it to count itself."""
import fnmatch, math, os, shutil, time
from uxlib import Ed, centre

FOV = math.radians(62)


def install_lesson(exe, lid):
    """A lesson the editor no longer ships (its map is what some checks stand on), from `checks/lessons` into the
    `lessons` folder next to a sandbox's exe, where the editor reads extra lessons."""
    d = os.path.join(os.path.dirname(exe), 'lessons')
    os.makedirs(d, exist_ok=True)
    shutil.copy(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'lessons', f'{lid}.json'), d)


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
        # a tile of the picker or a row of a scrolling card may lie below the fold: scroll it into sight
        area = 'lesson:list' if name.startswith('lesson:pick:') else 'build:view' if name.startswith(('build:', 'prop:')) else None
        if r and area:
            # the new-map checks drive the editor through nmlib, whose Ed scrolls by scroll_to
            r = self.e.reach(name, area=area) if hasattr(self.e, 'reach') else self.e.scroll_to(r, name, area=area)
        if not r:
            self.e.check(False, f'«{name}» on screen')
            return False
        self.e.inp({'move': centre(r)}, {'wait': 2}, {'click': 'left'}, frames=frames)
        return True

    def lesson(self):
        return (self.e.ui() or {}).get('lesson') or {}

    def start(self, cam_pos=None, cam_ang=None):
        """Picks the lesson on the start screen and waits for its practice map; the camera is set through the
        port when given (a lesson that counts the view's own moves sets it later)."""
        e = self.e
        e.settle(20)
        e.check(self.click('start:lessons', frames=10), 'start screen has «Обучение»')
        e.shot('lesson_picker')
        e.check(self.click(f'lesson:pick:{self.id}', frames=10), f'the {self.id} lesson is on the picker')
        self.wait_running()
        st = e.call(cmd='status')
        f = str(st.get('file', '')).lower()
        e.check('урок' in f or 'urok' in f, f'the lesson runs on its own new map ({st.get("file")})')
        e.check(self.lesson().get('id') == self.id and self.lesson().get('step') == 0, f'the lesson starts at step 1 ({self.lesson()})')
        if cam_pos is not None:
            self.aim(cam_pos, cam_ang)
        e.shot('lesson_start')

    def wait_running(self, lid=None):
        e = self.e
        lid = lid or self.id
        for _ in range(600):
            if e.call(cmd='status').get('loaded') and self.lesson().get('id') == lid:
                break
            time.sleep(0.5)
        e.settle(30)

    def aim(self, cam_pos, cam_ang):
        self.e.call(cmd='camera', pos=cam_pos, ang=cam_ang)
        self.e.settle(20)
        self.cam = self.e.call(cmd='camera')

    def ground(self, x, y):
        h = self.e.call(cmd='raycast', ground=True, **{'from': [x, y, 30000], 'dir': [0, 0, -1]}) or {}
        return h['point'][2] if h.get('hit') else 0.0

    def end_card(self, nxt=None, guide=()):
        """The card after the last step: what was learned, links into «Справочник», the next lesson."""
        e = self.e
        r = self.wait_mark('lesson:end', tries=40)
        u = e.ui() or {}
        e.check(r is not None and u.get('lesson_end') == self.id and not u.get('lesson'), f'the end card is up for {self.id} ({u.get("lesson_end")}, {u.get("lesson")})')
        e.shot('lesson_end')
        for g in guide:
            e.check(self.rects().get(f'lesson:guide:{g}') is not None, f'the end card links to the «Справочник» card {g}')
        if nxt:
            e.check(self.rects().get('lesson:next') is not None, f'the end card offers the next lesson ({nxt})')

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
        # the 3D view is drawn over the whole window, the panels on top of it: project into the camera's own size
        cv = self.e.call(cmd='status').get('camera_view') or {}
        w, h = cv.get('size') or [self.view()[2], self.view()[3]]
        t = math.tan(math.radians(cv.get('fov') or math.degrees(FOV)) / 2)
        nx, ny = xc / (zc * t * (w / h)), yc / (zc * t)
        return [(nx + 1) / 2 * w, (1 - ny) / 2 * h]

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
            # no lesson counts only when it ended on its own card, not when it never started or was left
            if (ls and (ls.get('step') or 0) > k) or (not ls and self.rects().get('lesson:end')):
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

    def labels(self, pat):
        """How many undo steps carry a label like `pat` (`*` for any text), as the lesson counts them."""
        return sum(1 for g in (self.e.call(cmd='history') or {}).get('undo', []) if fnmatch.fnmatchcase(g.get('label') or '', pat))

    def wait_step(self, pred, secs=25):
        end = time.time() + secs
        while time.time() < end:
            ls = self.lesson()
            if pred(ls):
                return True
            time.sleep(0.3)
        return False

    def back_show(self, k, pat, test=None, what=''):
        """Step k+1 was just done by hand: «Назад» takes its work back and stays there, «Показать» does it again
        and the step counts itself. `test()` tells whether the step's result is on the map."""
        e = self.e
        n0 = self.labels(pat)
        self.click('lesson:back', frames=10)
        e.check(self.wait_step(lambda ls: ls.get('step') == k, 10), f'«Назад» goes back to step {k + 1} ({self.lesson().get("step")})')
        e.settle(10)
        n1 = self.labels(pat)
        e.check(n1 < n0, f'«Назад» takes back «{pat}» ({n0} -> {n1})')
        if test:
            e.check(not test(), f'after «Назад» {what} is gone from the map')
        e.shot(f'lesson_back_{k + 1}')
        e.check(self.click('lesson:show', frames=10), f'step {k + 1} has «Показать»')
        ok = self.wait_step(lambda ls: not ls or (ls.get('step') or 0) > k)
        e.check(ok, f'step {k + 1} counts itself after «Показать» ({self.lesson().get("step")})')
        e.settle(10)
        e.check(self.labels(pat) >= n0, f'«Показать» makes «{pat}» again ({self.labels(pat)})')
        if test:
            e.check(test(), f'after «Показать» {what} is on the map again')
        e.shot(f'lesson_show_{k + 1}')

    def finish(self):
        for x in self.notes:
            print('NOTE', x)
        return 1 if self.e.done() else 0
