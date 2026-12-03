"""«О программе» opens from the start screen and from «Файл» with a map open, by real clicks; it lies whole inside
the window, names the build the editor reports on the port (`status.build`, the form of the builds/dev folders),
«Скопировать» gives the version line, and Esc, «Закрыть» and the cross close it. Nothing in it is cut or
overlapping, with the licences folded and unfolded.

The system clipboard is not read or written: an editor driven through the port leaves it to the person at the
desk, and reports what «Скопировать» took (`app state` → `about_copied`).

usage: ux_about.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG; WF_WINDOW / WF_SCALE as the
run sets them; UX_ABOUT_DEV=1 accepts a developer build, dev-<hash>, instead of a published one)
"""
import os, re, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, new_map, png_size, until

e = Ed()
DEV = os.environ.get('UX_ABOUT_DEV') == '1'
PUBLISHED = re.compile(r'^\d{8}-\d{6}-[0-9a-f]{7,}$')
DEVFORM = re.compile(r'^dev-[0-9a-f]{7,}(-dirty)?$')


def ui():
    return e.ui() or {}


def rects():
    return ui().get('rects') or {}


def state():
    return e.call(cmd='app', op='state')


def is_open():
    return bool(state().get('about'))


def finite(r):
    return r is not None and all(isinstance(v, (int, float)) for v in r)


until(lambda: ui().get('screen') == 'start', 60)
e.settle(20)
st = e.status()
build = st.get('build')
form = DEVFORM if DEV else PUBLISHED
e.check(bool(build) and bool(form.match(build)), f'status.build is a {"developer" if DEV else "published"} build identifier: {build!r}')
app = state()
e.check(app.get('build') == build, f'app state names the same build: {app.get("build")!r}')
line = app.get('build_line') or ''
e.check(build in line and line.startswith('Rusty Hammer ') and 'собрана' in line, f'the version line names it: {line!r}')
months = 'января февраля марта апреля мая июня июля августа сентября октября ноября декабря'.split()
e.check(any(f' {m} ' in line for m in months), f'the build date is in words: {line!r}')
if not DEV:
    d = build[:8]
    e.check(f'{int(d[6:8])} {months[int(d[4:6]) - 1]} {d[:4]}, {build[9:11]}:{build[11:13]}' in line, f'the date is the one in the identifier {build[:15]}')


def win_px(name):
    """The window in the units of the marks: the shot is in pixels, marks in points (WF_SCALE stands in for the
    Windows display scale)."""
    f = float(os.environ.get('WF_SCALE') or 1.0)
    w, h = png_size(e.shot(name))
    return round(w / f), round(h / f)


def look(where):
    """The About window is whole inside the editor window and none of its text is cut or overlapping."""
    e.settle(4)
    time.sleep(0.2)
    u = ui()
    r = (u.get('rects') or {}).get('about:win')
    w, h = win_px(where)
    inside = finite(r) and r[0] >= -1 and r[1] >= -1 and r[2] <= w + 1 and r[3] <= h + 1 and r[2] - r[0] > 200 and r[3] - r[1] > 150
    e.check(inside, f'{where}: the window lies whole inside the {w}x{h} window: {r}')
    t = u.get('texts') or {}
    mine = lambda b: finite(r) and b and b[0] >= r[0] - 2 and b[2] <= r[2] + 2 and b[1] >= r[1] - 2 and b[3] <= r[3] + 2
    cut = [c['text'] for c in t.get('cut') or [] if mine(c.get('rect'))]
    over = [f"{o['a']} / {o['b']}" for o in t.get('overlap') or [] if mine(o.get('a_rect'))]
    e.check(not cut and not over, f'{where}: nothing cut or overlapping in it: cut {cut}, over {over}')
    shown = state().get('about_shown') or []
    e.check(any(build in s for s in shown) and any(s.startswith('Собрана ') for s in shown), f'{where}: it shows the build and its date: {shown}')
    return r


def open_by(mark, where):
    # the File menu scrolls when it is taller than the window, «О программе» last in it
    r = e.reach(mark, 'file:menu') if mark.startswith('file:') else e.mark(mark)
    if not e.check(finite(r), f'{where}: «О программе» is on screen ({mark} {r})'):
        return None
    e.click(centre(r), frames=8)
    e.check(until(is_open, 5), f'{where}: a click on it opens the window')
    until(lambda: finite(rects().get('about:win')), 5)
    return look(where)


# ---------------------------------------------------------------- the start screen
open_by('start:about', 'start')
b = e.mark('about:copy')
if e.check(finite(b), 'it has «Скопировать»'):
    e.click(centre(b), frames=6)
    got = until(lambda: state().get('about_copied'), 5)
    e.check(got == line, f'«Скопировать» takes the version line: {got!r}')
    e.shot('start_copied')
e.key('Escape', frames=6)
e.check(until(lambda: not is_open(), 5), 'Esc closes it')
e.check(not finite(rects().get('about:win')), 'and it is gone from the screen')

open_by('start:about', 'start_again')
b = e.mark('about:close')
if e.check(finite(b), 'it has «Закрыть»'):
    e.click(centre(b), frames=6)
    e.check(until(lambda: not is_open(), 5), '«Закрыть» closes it')

r = open_by('start:about', 'start_cross')
if finite(r):
    # the cross sits at the right end of the title bar, 22 points in from the corner (seen on the shots)
    x = [r[2] - 22, r[1] + 22]
    e.click(x, frames=6)
    e.check(until(lambda: not is_open(), 5), f'the cross in the title bar closes it (clicked at {[round(c) for c in x]})')
    if is_open():
        e.key('Escape', frames=6)

r = open_by('start:about', 'start_licences')
h = e.mark('about:licences')
if finite(h):
    e.click(centre(h), frames=10)
    e.settle(10)
    look('start_licences_open')
    e.click(centre(e.mark('about:licences')), frames=10)
e.key('Escape', frames=6)
until(lambda: not is_open(), 5)

# ---------------------------------------------------------------- with a map open
maps = new_map(e, 'about')
e.settle(30)
m = e.mark('menu:Файл')
if e.check(finite(m), 'the menu bar has «Файл»'):
    e.click(centre(m), frames=8)
    open_by('file:app.about', 'map_menu')
    work = [rects().get('status'), rects().get('menu:Файл')]
    r = rects().get('about:win')
    e.check(finite(r) and (not finite(work[1]) or r[1] >= work[1][3] - 1), f'over a map it stays below the menu bar: {r}')
    h = e.mark('about:licences')
    if finite(h):
        e.click(centre(h), frames=10)
        e.settle(10)
        look('map_licences_open')
        e.click(centre(e.mark('about:licences')), frames=10)
    e.key('Escape', frames=6)
    e.check(until(lambda: not is_open(), 5), 'over a map Esc closes it')
    e.check(state().get('map') is not None and not state().get('start_screen'), 'the map stays open')

n = e.done()
if not n:
    shutil.rmtree(maps, ignore_errors=True)
sys.exit(1 if n else 0)
