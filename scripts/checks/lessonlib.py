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

    def in_sight(self, names=None, secs=3.0):
        """The control the shown step's highlight is on (or those of `names` the step points at) is fully in
        sight: the lesson scrolls a card or list to it itself. Only what is drawn is asked; a build without
        `lesson.point` in its report is not."""
        end = time.time() + secs
        while True:
            ls = self.lesson()
            pt = ls.get('point')
            if pt is None:
                return True
            want = names if names is not None else [n for n in pt if ls.get('lead') and fnmatch.fnmatchcase(ls['lead'], n)]
            pt = {n: v for n, v in pt.items() if n in want}
            hid = [n for n, v in pt.items() if v is False]
            if not hid or time.time() > end:
                break
            time.sleep(0.1)
        if pt:
            self.e.check(not hid, f'step {(ls.get("step") or 0) + 1}: what it points at is in sight without scrolling ({hid or sorted(pt)})')
        return not hid

    def take(self, name, group='build'):
        """A tool of a group's row; a narrow view (a large interface) puts the last ones behind «…»."""
        if not self.rects().get(name):
            row = self.rects().get(f'group:row:{group}')
            if not self.rects().get(f'group:more:{group}') and not row:
                self.click(f'group:{group}', frames=6)
            elif row and not self.rects().get(f'group:more:{group}'):
                # folded to the tool in hand: it opens while the pointer is on it
                self.e.inp({'move': [(row[0] + row[2]) / 2, (row[1] + row[3]) / 2]}, frames=6)
            if not self.wait_mark(name, tries=5) and self.rects().get(f'group:more:{group}'):
                self.click(f'group:more:{group}', frames=6)
        return self.click(name)

    def reach(self, name, area):
        """Scrolls a control into view as a person would, unless the step points at it by its own name: that one
        the lesson must bring into sight itself, and `click` asserts it did."""
        self.wait_mark(name, tries=20)
        if name in (self.lesson().get('point') or {}):
            return self.rects().get(name)
        return self.e.reach(name, area=area)

    def click(self, name, frames=8):
        # on a small interface the card shows one line; what else it has is under «Подробнее», as for a person
        if name.startswith('lesson:') and not self.rects().get(name) and self.rects().get('lesson:more'):
            self.click('lesson:more', frames=6)
        r = self.wait_mark(name, tries=20, frames=4)
        # drawn now, so a control the step points at is in the report
        if r and name in (self.lesson().get('point') or {}):
            self.in_sight([name])
            r = self.rects().get(name) or r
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
        self.in_sight()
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
        self.aimed = (cam_pos, cam_ang)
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

    # what draws over the 3D view (names or name prefixes of marks): a point under one of these is the check's
    # miss, not the lesson's
    COVERS = ('lesson:card', 'lesson:offer', 'keys:panel', 'keys:sheet', 'starter:panel', 'group:row:', 'daylight:', 'shape:card', 'water:card')

    def blocked(self, p, pad=0, layout=None):
        """Why a window point is not in the open 3D view, or None when it is. `layout`: the view and the marks
        read once for many points."""
        v, rs = layout or (self.view(), self.rects())
        # rects come as [x0, y0, x1, y1]
        if not (v[0] + 4 + pad <= p[0] <= v[2] - 4 - pad and v[1] + 4 + pad <= p[1] <= v[3] - 4 - pad):
            return 'outside the view'
        under = sorted({n for n, r in rs.items() if n.startswith(self.COVERS) and r[0] - pad <= p[0] <= r[2] + pad and r[1] - pad <= p[1] <= r[3] + pad})
        return 'under ' + ','.join(under) if under else None

    def free(self, *pts):
        """Every window point lies in the open 3D view: inside the view between the side panels, clear of the
        lesson card, offers, the tool row and the key panel. Fails loudly: a window or a scale where the check
        cannot see its spot shows up as the check's own miss."""
        for p in pts:
            why = self.blocked(p)
            if why:
                self.e.check(False, f'the check aims at an open spot of the view ({[round(c) for c in p]} {why})')
                return False
        return True

    def fit(self, pts, pad=24):
        """Moves the check's camera, from where it was aimed last, until every world point shows in the open view
        with `pad` pixels around it: a large interface leaves less of the view, and a fixed close-up then lands
        its points under a panel. The camera keeps its angles; it slides back or forward along the look, to the
        sides and up. Nothing moves when the points already show."""
        # a row or card opened by the last click draws a frame later
        self.e.settle(4)
        # aimed through the view as it is now: the lesson or a «Показать» may have moved it since the check did
        self.cam = self.e.call(cmd='camera') or self.cam
        if not self.cam or all(not self.blocked(self.px(p), pad) for p in pts):
            return True
        pos, ang = self.aimed if getattr(self, 'aimed', None) else (self.cam['pos'], self.cam['ang'])
        yaw = math.radians(ang[1])
        fx, fy, sx, sy = math.cos(yaw), math.sin(yaw), math.sin(yaw), -math.cos(yaw)
        # nearest moves first; higher up the points draw together towards the middle of the view
        moves = sorted(((a, s, h) for h in (0, 300, 700, 1200, 1800) for a in (0, -200, 200, -400, 400, -600, 600, -900, -1200, -1600) for s in (0, 250, -250, 500, -500) if a or s or h),
                       key=lambda m: abs(m[0]) + abs(m[1]) + abs(m[2]))
        for along, side, up in moves:
            at = [pos[0] + fx * along + sx * side, pos[1] + fy * along + sy * side, pos[2] + up]
            # a slide back or forward can put the camera inside a block or behind the wall it aims at
            if not self.sees(at, pts):
                continue
            self.e.call(cmd='camera', pos=at, ang=ang)
            self.e.settle(6)
            self.cam = self.e.call(cmd='camera')
            if all(not self.blocked(self.px(p), pad) for p in pts):
                self.aimed = (at, ang)
                self.e.settle(10)
                return True
        print(f'fit: no open spot for {[[round(c) for c in p] for p in pts]} from {[round(c) for c in pos]}, layout {self.view()} {sorted(n for n in self.rects() if n.startswith(self.COVERS))}', flush=True)
        self.aim(pos, ang)
        return False

    def sees(self, at, pts):
        """Nothing of the map stands between a camera at `at` and the world points. Rays both ways: one cast from
        inside a block passes its faces from behind, so the ray back from the point catches a camera in a block."""
        for p in pts:
            d = [p[i] - at[i] for i in range(3)]
            n = math.sqrt(sum(c * c for c in d)) or 1.0
            u = [c / n for c in d]
            fwd = self.e.call(cmd='raycast', **{'from': at, 'dir': u}) or {}
            back = self.e.call(cmd='raycast', **{'from': [p[i] - u[i] * 6 for i in range(3)], 'dir': [-c for c in u]}) or {}
            # a thing the point stands on or in (a barrel's body around its foot) is not in the way
            tol = min(40.0, n / 4)
            if fwd.get('hit') and math.dist(at, fwd['point']) < n - tol:
                return False
            if back.get('hit') and math.dist(p, back['point']) < n - tol:
                return False
        return True

    def open_spot(self, dx=0, dy=0, pad=16):
        """A window point in the open view, nearest its middle, from which a move by (dx, dy) stays open too:
        for drags that turn or fly the view, where any spot of the map will do."""
        lay = (self.view(), self.rects())
        v = lay[0]
        c = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
        grid = sorted(([x, y] for x in range(int(v[0]), int(v[2]), 24) for y in range(int(v[1]), int(v[3]), 24)), key=lambda p: math.hypot(p[0] - c[0], p[1] - c[1]))
        for p in grid:
            if not self.blocked(p, pad, lay) and not self.blocked([p[0] + dx, p[1] + dy], pad, lay):
                return p
        self.e.check(False, f'an open spot of the view for a move by {dx}, {dy}')
        return c

    def tap_w(self, p, pad=24):
        """A click on a world point, with the camera moved first if the point is not in the open view."""
        self.fit([p], pad)
        self.tap(self.px(p))

    def drag_w(self, a, b, frames=20, pad=24):
        self.fit([a, b], pad)
        self.drag(self.px(a), self.px(b), frames)

    def drag(self, a, b, frames=20):
        self.free(a, b)
        self.e.inp({'move': a}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': b, 'frames': frames}}, {'wait': 3}, {'release': 'left'}, frames=10)

    def stroke(self, pts, per=6, hold=0):
        """A held-button brush stroke through world points, moved in small steps; hold ms of wall time with the
        button down at each point (raise and lower work by time)."""
        self.fit(pts)
        q = [self.px(p) for p in pts]
        self.free(*q)
        ev =[{'move': q[0]}, {'wait': 3}, {'press': 'left'}] + ([{'sleep': hold}] if hold else [])
        for a, b in zip(q, q[1:]):
            ev += [{'move': [a[0] + (b[0] - a[0]) * k / per, a[1] + (b[1] - a[1]) * k / per]} for k in range(1, per + 1)]
            ev.append({'sleep': hold} if hold else {'wait': 2})
        ev += [{'wait': 3}, {'release': 'left'}]
        self.e.inp(*ev, frames=10)

    def tap(self, p):
        self.free(p)
        self.e.inp({'move': p}, {'wait': 4}, {'move': [p[0] + 1, p[1]]}, {'wait': 2}, {'click': 'left'}, frames=10)

    def done(self, k, what, wait=40):
        e = self.e
        for _ in range(wait):
            ls = self.lesson()
            # no lesson counts only when it ended on its own card, not when it never started or was left
            if (ls and (ls.get('step') or 0) > k) or (not ls and self.rects().get('lesson:end')):
                e.check(True, f'step {k + 1} counts itself: {what}')
                if ls:
                    self.in_sight()
                # a build without the count in its report (older than these checks) is not asked
                if ls and 'ghost' in ls and self.pictured(ls['step']):
                    end = time.time() + 3
                    while not self.lesson().get('ghost') and time.time() < end:
                        time.sleep(0.1)
                    e.check(bool(self.lesson().get('ghost')), f'step {ls["step"] + 1} draws its picture ({self.lesson().get("ghost")} shapes)')
                if ls:
                    self.picture_clear()
                return True
            e.settle(10)
        e.check(False, f'step {k + 1} counts itself: {what} (still on {self.lesson().get("step")})')
        e.shot(f'lesson_stuck_{k + 1}')
        self.click('lesson:skip', frames=10)
        return False

    def picture_clear(self, secs=8.0):
        """The step's picture (the frame to draw, the ring or arrow to follow) lies whole in the view, clear of the
        lesson card, the keys, the tool column and the cards over the view. Asked on every step that draws one,
        with the view the step was reached with; the card and the keys step aside within a frame or two, the view moves to the picture once the step has stood for 0,8 s, and glides there."""
        end = time.time() + secs
        # the lesson settles the view for the step first (`framed`); a person looks before reaching for the map
        if self.rects().get('lesson:ghost_at'):
            while time.time() < end and not self.lesson().get('framed'):
                time.sleep(0.15)
            last = None
            while time.time() < end:
                p = (self.e.call(cmd='camera') or {}).get('pos')
                if p == last:
                    break
                last = p
                time.sleep(0.25)
            # points on the map are aimed through the view as it now is, not as the check last set it
            self.cam = self.e.call(cmd='camera')
            self.aimed = None
        moved = False
        while True:
            rs = self.rects()
            g = rs.get('lesson:ghost_at')
            if not g:
                return True
            v = self.view()
            out = not (v[0] - 4 <= g[0] and g[2] <= v[2] + 4 and v[1] - 4 <= g[1] and g[3] <= v[3] + 4)
            under = sorted(n for n, r in rs.items() if n.startswith(self.COVERS) and r[0] < g[2] and g[0] < r[2] and r[1] < g[3] and g[1] < r[3])
            if not out and not under or time.time() > end:
                break
            if any(n.startswith('group:row:') for n in under) and not moved:
                # the pointer still rests on the column after a tool was taken there: a person goes on to the
                # map, and the column folds to the tool in hand
                self.e.inp({'move': [(g[0] + g[2]) / 2, (g[1] + g[3]) / 2]}, frames=4)
                moved = True
            time.sleep(0.15)
        step = (self.lesson().get('step') or 0) + 1
        ok = not out and not under
        self.e.check(ok, f'step {step}: its picture shows whole and clear ({[round(c) for c in g]}{" past the view" if out else ""}{" under " + ",".join(under) if under else ""})')
        if not ok:
            self.e.shot(f'picture_{step}')
        return ok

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
        # a «Показать» may fly the view: points after this are aimed from the check's camera again
        if getattr(self, 'aimed', None):
            self.aim(*self.aimed)
        # the step it went on to fits the view to its own picture once more: aim through that view
        ls = self.lesson()
        if ls:
            if self.pictured(ls.get('step') or 0):
                self.wait_mark('lesson:ghost_at', tries=20)
            self.picture_clear()

    def part(self, k, n, of, name=None):
        """The lesson has come to step k, the first of part n of `of`: the card says which part and that one can stop
        here; the part's own view has had time to come in before the check aims its camera."""
        e = self.e
        ok = self.wait_step(lambda ls: ls.get('step') == k, 15)
        ls = self.lesson()
        e.check(ok and ls.get('part') == n and ls.get('parts') == of and ls.get('part_at') == k,
                f'step {k + 1} opens part {n} of {of} ({ls.get("part")}/{ls.get("parts")} at {ls.get("part_at")}, «{ls.get("part_name")}»)')
        if name:
            e.check(ls.get('part_name') == name, f'part {n} is «{name}» ({ls.get("part_name")})')
        e.check(self.wait_mark('lesson:part', tries=20) is not None, f'the card heads part {n}')
        if n > 1 and k > 0:
            e.check(self.wait_mark('lesson:note', tries=20) is not None, f'part {n}: the card says the last part is done and one can stop')
        time.sleep(1.2)
        e.settle(6)
        want = self.part_cam(k)
        if want:
            cam = e.call(cmd='camera') or {}
            p, ang = cam.get('pos') or [0, 0, 0], cam.get('ang') or [0, 0]
            near = math.hypot(p[0] - want[0], p[1] - want[1]) < 64
            # a small view: the lesson stepped back or aside from the part's place, the same way facing, so the
            # step's picture fits what is free of the card and the panels
            want_ang = self.part_ang(k)
            framed = bool(self.rects().get('lesson:ghost_at')) and want_ang is not None and abs(ang[0] - want_ang[0]) < 2 and abs((ang[1] - want_ang[1] + 180) % 360 - 180) < 2
            e.check(near or framed, f'part {n}: the view has come to the part\'s place ({[round(x) for x in p[:2]]} vs {want[:2]}{", moved to fit its picture" if framed and not near else ""})')
        card = self.rects().get('lesson:card')
        rs = self.rects()
        view, keys = rs.get('view'), rs.get('keys:panel')
        if card and view:
            inside = view[0] - 1 <= card[0] and view[1] - 1 <= card[1] and card[2] <= view[2] + 1 and card[3] <= view[3] + 1
            on_keys = bool(keys) and card[0] < keys[2] and keys[0] < card[2] and card[1] < keys[3] and keys[1] < card[3]
            e.check(inside and not on_keys, f'part {n}: the card stays in the view under the tabs and off the keys (card {card}, view {view}, keys {keys})')
        cut = [c for c in ((e.ui() or {}).get('texts') or {}).get('cut') or []
               if card and card[0] - 2 <= c['box'][0] and c['box'][2] <= card[2] + 2 and card[1] - 2 <= c['box'][1] and c['box'][3] <= card[3] + 2]
        if self.rects().get('lesson:more'):
            # the short card of a large interface cuts its lines on purpose; «…» opens it in full
            e.check(card is not None, f'part {n}: the short card is on screen, «…» opens it ({len(cut)} lines cut)')
        else:
            e.check(card is not None and not cut, f'part {n}: no text of the card is cut ({[c.get("text") for c in cut][:3]})')
        # from the part's own view, the way a person comes to it
        self.picture_clear()
        e.shot(f'part_{n}')

    def steps(self):
        import json
        p = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'assets', 'lessons', f'{self.id}.json')
        try:
            return json.load(open(p, encoding='utf-8-sig'))['steps']
        except (OSError, ValueError, KeyError):
            return []

    def part_ang(self, k):
        """The angles of step k's own camera, as the lesson file has it."""
        steps = self.steps()
        for b in (steps[k].get('begin') or []) if k < len(steps) else []:
            if b.get('cam'):
                return b['cam'][1]
        return None

    def pictured(self, k):
        """Step k should draw a picture on the map: its own `ghost`, or a «Показать» that places, draws or
        drags at map points (a click on a mark or a camera move draws nothing)."""
        steps = self.steps()
        if k >= len(steps):
            return False
        s = steps[k]
        if s.get('ghost'):
            return True
        num = lambda p: isinstance(p, list) and len(p) >= 2 and all(isinstance(x, (int, float)) for x in p[:2])
        for v in s.get('show') or []:
            c, op = v.get('cmd'), v.get('op')
            if c in ('arrow', 'ring') or (c in ('brush', 'box') and 'lo' in v and 'hi' in v):
                return True
            if c == 'house' and (('a' in v and 'b' in v) or (op == 'opening' and 'near' in v)):
                return True
            if c == 'place' and num(v.get('pos')):
                return True
            if c == 'hand' and any(num(m.get('tap')) or num(m.get('rtap')) or (isinstance(m.get('drag'), list) and len(m['drag']) == 2 and all(num(x) for x in m['drag'])) for m in v.get('do') or []):
                return True
        return False

    def part_cam(self, k):
        """Where step k's `begin` puts the camera, as the lesson file has it; None when the part keeps the view."""
        steps = self.steps()
        for b in (steps[k].get('begin') or []) if k < len(steps) else []:
            if b.get('cam'):
                return b['cam'][0]
        return None

    def things(self, word=None, near=None, r=400):
        """Point things of the map, by a word of their model and around a point (x, y)."""
        st = self.e.call(cmd='list', limit=2000) or {}
        out = []
        for t in st.get('entities', st.get('items', [])):
            if word and not any(w in (t.get('model') or '').lower() for w in word.split('|')):
                continue
            o = t.get('origin') or t.get('pos') or [0, 0, 0]
            if isinstance(o, str):
                o = [float(x) for x in o.split()]
            t['origin'] = o
            if near and math.hypot(o[0] - near[0], o[1] - near[1]) > r:
                continue
            out.append(t)
        return out

    def finish(self):
        for x in self.notes:
            print('NOTE', x)
        return 1 if self.e.done() else 0
