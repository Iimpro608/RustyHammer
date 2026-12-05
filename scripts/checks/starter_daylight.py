"""The panels over the bottom of a new map's view, through real input: «С чего начать» (starter:panel), the keys
panel (keys:panel) and the light switch with its offer (daylight:card). None of them overlaps another, all stay
inside the 3D view (off the tool column), and a click on the offer's «Не надо» lands on «Не надо»: the offer goes,
no starter tile is taken, the tool stays. With the tiles up the offer may wait; once they are put away it shows.

usage: starter_daylight.py   env SD_SB (sandbox), SD_EXE (editor), SD_SCALE (UI scale), SD_FULL=1 («Полный»), SD_LANG=en,
       SD_WINDOW (1280x800 by default)"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
os.environ['WF_NM_SB'] = os.environ.get('SD_SB') or os.environ.get('WF_NM_SB') or os.path.join(os.environ.get('TEMP', '.'), 'starter_daylight')
import nmlib
from nmlib import Ed, check, finish

scale = float(os.environ.get('SD_SCALE') or 1)
full = os.environ.get('SD_FULL') == '1'
tag = f'sd{int(scale * 100)}{"f" if full else "s"}{os.environ.get("SD_LANG", "")}'
if os.environ.get('SD_EXE'):
    nmlib.install_copy(os.environ['SD_EXE'])
os.makedirs(nmlib.SHOTS, exist_ok=True)
if os.path.exists(nmlib.W + '/settings.json'):
    os.remove(nmlib.W + '/settings.json')
env = {'WF_TOOLSPP': 'none'}
if scale != 1:
    env['WF_SCALE'] = str(scale)
if os.environ.get('SD_LANG'):
    env['WF_LANG'] = os.environ['SD_LANG']
SIZE = os.environ.get('SD_WINDOW') or '1280x800'
e = Ed(tag + ('' if SIZE == '1280x800' else SIZE), extra_env=env, size=SIZE)


# how far the side panel's edge is pulled left: at 125 % in 1280×800 the view is left about 330 wide
NARROW = 230


def meets(a, b):
    return a[0] < b[2] - 0.5 and b[0] < a[2] - 0.5 and a[1] < b[3] - 0.5 and b[1] < a[3] - 0.5


def within(a, v):
    return a[0] >= v[0] - 0.5 and a[1] >= v[1] - 0.5 and a[2] <= v[2] + 0.5 and a[3] <= v[3] + 0.5


def steady():
    """The marks once looks a frame apart agree five times running: the panels place each other from the last
    frame, so two that keep pushing each other would flip every frame and never settle."""
    last, same = None, 0
    for _ in range(80):
        e.settle(1)
        r = e.rects()
        now = {k: r.get(k) for k in ('starter:panel', 'keys:panel', 'daylight:card', 'daylight:switch', 'daylight:offer_no', 'daylight:offer_yes', 'view')}
        same = same + 1 if now == last else 0
        if same >= 5:
            return r
        last = now
    check(False, f'the panels settle in place (still moving: {now})')
    return r


def layout(what):
    r = steady()
    v = r.get('view')
    shown = {k: r[k] for k in ('starter:panel', 'keys:panel', 'daylight:card') if r.get(k)}
    print(f'   {what}: view {v}', {k: [round(x) for x in b] for k, b in shown.items()},
          {k: r.get(k) and [round(x) for x in r[k]] for k in ('daylight:switch', 'daylight:offer_no')})
    names = list(shown)
    clash = [(a, b) for i, a in enumerate(names) for b in names[i + 1:] if meets(shown[a], shown[b])]
    check(not clash, f'{what}: no panel over another {clash}')
    out = [k for k, b in shown.items() if v and not within(b, v)]
    check(not out, f'{what}: every panel inside the 3D view, off the tool column {out}')
    # what is drawn on top must be what a click takes: the switch and the offer's buttons are clear of the others
    for k in ('daylight:switch', 'daylight:offer_no', 'daylight:offer_yes'):
        if r.get(k):
            hit = [o for o in ('starter:panel', 'keys:panel') if r.get(o) and meets(r[k], r[o])]
            check(not hit, f'{what}: {k} is not under {hit}')
    return r


try:
    e.settle(5)
    e.call(cmd='new_map', name='starter daylight', size='small', time='day', dir=nmlib.MAPS, force=True)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    if full:
        e.call(cmd='settings', set={'simple': False})
    e.settle(10)
    check(e.wait_rect('starter:panel', 20) is not None, '«С чего начать» is up on the new map')
    tool0 = e.ui().get('tool')
    r = layout('with «С чего начать»')
    check(not r.get('daylight:offer_no'), '«С чего начать» first: the light offer waits while the tiles show')
    print(e.shot('with_tiles'))
    v = r['view']
    y = (v[1] + v[3]) / 2

    def pull(to):
        """The right panel's edge pulled by the mouse to x `to`."""
        x = e.rect('view')[2]
        e.inp({'move': [x + 2, y]}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [to, y], 'frames': 12}}, {'wait': 2}, {'release': 'left'}, frames=10)
        return e.rect('view')[2]

    # the right panel pulled wide by its edge: a narrow view where the tiles take two columns and most of the height
    right = pull(v[2] - NARROW)
    check(right < v[2] - NARROW / 2, f'the side panel took the drag: view right {v[2]} -> {right}')
    layout(f'view narrowed by {NARROW}')
    print(e.shot('narrow'))
    answered = False
    if e.rect('daylight:offer_no'):
        e.click('daylight:offer_no', frames=10)
        answered = True
        check(not steady().get('daylight:offer_no') and e.ui().get('tool') == tool0, '«Не надо» in the narrow view lands on «Не надо»')
    right = pull(v[2])
    check(abs(right - v[2]) < 4, f'and back: view right {right}')
    r = layout('wide again')
    if answered:
        pass
    elif r.get('daylight:offer_no'):
        e.click('daylight:offer_no', frames=10)
        r2 = steady()
        check(not r2.get('daylight:offer_no'), '«Не надо» takes the offer away')
        check(e.ui().get('tool') == tool0 and not (e.ui().get('water') or {}).get('armed'), f'«Не надо» takes no tile ({e.ui().get("tool")})')
        check(r2.get('starter:panel') is not None, 'the tiles stay')
    else:
        # the tiles first: the offer waits until they are put away
        e.click('starter:close', frames=10)
        check(e.rect('starter:panel') is None, '«Убрать» puts the tiles away')
        vw = e.rect('view')
        if vw[2] - vw[0] < 480 or vw[3] - vw[1] < 500:
            # a small view keeps only the switch: the offer waits for a bigger window
            e.settle(20)
            check(e.rect('daylight:offer_no') is None and e.rect('daylight:switch') is not None, f'a small view {vw}: only the switch, the offer waits')
            layout('small view, tiles away')
            print(e.shot('small'))
            raise SystemExit(finish())
        check(e.wait_rect('daylight:offer_no', 10) is not None, 'then the light offer shows')
        layout('after «Убрать»')
        print(e.shot('offer'))
        e.click('daylight:offer_no', frames=10)
        r2 = steady()
        check(not r2.get('daylight:offer_no'), '«Не надо» takes the offer away')
        check(e.ui().get('tool') == tool0 and not (e.ui().get('water') or {}).get('armed'), f'«Не надо» takes nothing else ({e.ui().get("tool")})')
    s = e.call(cmd='settings')
    seen = (s.get('settings') or s).get('game_view_hint_seen')
    check(seen is True, f'the offer is answered for good ({seen})')
    layout('after the answer')
    print(e.shot('after'))
finally:
    e.stop()
finish()
