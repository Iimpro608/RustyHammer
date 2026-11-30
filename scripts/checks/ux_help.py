"""«Как пользоваться» never opens by itself: not on the first start of a clean profile, not after the tour
is put away with Esc, not behind the build window after F9. It opens from F1 and from its button on the
top bar, and closes the same way.

usage: ux_help.py first|again   (editor started with --start; `first` — settings without tour_done, so the
tour must come up by itself; `again` — a profile that has seen the tour: nothing at all comes up)
"""
import shutil, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from uxlib import Ed, centre, new_map, until

FIRST = (sys.argv[1:] or ['first'])[0] == 'first'
e = Ed()


def ui():
    return e.ui() or {}


def is_open():
    u = ui()
    return bool(u.get('help')) or 'help:lessons' in (u.get('rects') or {})


def stays_closed(secs, what):
    """The help window is not open at any moment of the next `secs` seconds."""
    end = time.time() + secs
    seen = False
    while time.time() < end:
        seen = seen or is_open()
        time.sleep(0.1)
    e.check(not seen, f'{what}: «Как пользоваться» stays closed for {secs:.0f} s')


def dialog():
    return e.call(cmd='compile', op='status').get('dialog')


maps = new_map(e, 'help')
if FIRST:
    e.check(until(lambda: ui().get('tour') is not None, 20), 'first start: the tour comes up by itself')
    u = ui()
    e.check(u.get('tour') == 0 and not is_open(), f'the tour is on its first card and the help window is not under it (tour {u.get("tour")}, help {u.get("help")})')
    e.shot('help_tour')
    e.key('Escape', frames=6)
    e.check(until(lambda: ui().get('tour') is None, 5), 'Esc puts the tour away')
    stays_closed(4, 'after Esc on the tour')
    e.shot('help_after_tour_esc')
else:
    stays_closed(8, 'a later start')
    e.check(ui().get('tour') is None, 'a later start: no tour either')
    e.shot('help_later_start')

e.key('F9', frames=6)
e.check(until(dialog, 8), 'F9 opens the build window')
stays_closed(3, 'with the build window open')
e.shot('help_build_window')
e.key('Escape', frames=6)
e.check(until(lambda: not dialog(), 5), 'Esc closes the build window')
stays_closed(3, 'after the build window')
e.shot('help_after_build')

# the two ways a person opens it
e.key('F1', frames=6)
e.check(until(is_open, 5) and ui().get('help'), 'F1 opens «Как пользоваться»')
e.shot('help_f1')
e.key('Escape', frames=6)
e.check(until(lambda: not is_open(), 5), 'Esc closes it')
b = until(lambda: ui().get('rects', {}).get('top:help'), 5)
if e.check(b is not None, 'the «?» button is on the top bar'):
    e.click(centre(b), frames=6)
    e.check(until(is_open, 5) and ui().get('help'), 'the «?» button opens it')
    e.shot('help_button')
    e.click(centre(b), frames=6)
    e.check(until(lambda: not is_open(), 5), 'the same button closes it')
stays_closed(3, 'after closing')

n = e.done()
if not n:
    shutil.rmtree(maps, ignore_errors=True)
sys.exit(1 if n else 0)
