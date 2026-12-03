"""«Размер интерфейса» inside the editor, by real input: the slider of the settings window dragged 1.0 → 1.25 →
1.5 → 1.0 lays the editor out as the same Windows scaling does (WF_SCALE), with no frame where a press lands
elsewhere, and the size chosen is there again after a restart.

    scale_zoom.py ref       under WF_SCALE=1.25 or 1.5: writes what the main screen and the settings window look
                            like (marks in screen pixels, a window shot) beside the results
    scale_zoom.py zoom      under WF_SCALE=1.0: drags the slider through the sizes, compares each with its ref,
                            ends at 150 % and leaves the editor to save it
    scale_zoom.py restart   the same settings file: the editor opens at 150 % and looks as the ref; back to 100 %

env WF_PORT, WF_SHOTS, WF_TAG, WF_SCALE, WF_WINDOW, ZOOM_REF (folder of the refs)
"""
import json, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until

MODE = sys.argv[1] if len(sys.argv) > 1 else 'zoom'
SIZE = os.environ.get('WF_WINDOW', '1280x800')
OS_SCALE = float(os.environ.get('WF_SCALE') or 1.0)
REF = os.environ.get('ZOOM_REF') or os.path.join(os.path.dirname(os.path.abspath(os.environ.get('WF_SHOTS', '.'))), 'zoomref')
os.makedirs(REF, exist_ok=True)
# marks that follow the clock or the load, not the layout
VOLATILE = ('status:', 'settings:speed', 'top:saved', 'toast', 'explain')

e = Ed()
e.wait_loaded()
e.settle(20)
e.call(cmd='settings', set={'simple': False})
e.call(cmd='camera', pos=[-8176, 12108, 1500], ang=[70, 90])
e.settle(10)


def ui():
    return e.ui()


def rects():
    return ui().get('rects') or {}


def esc(n=1):
    for _ in range(n):
        e.inp({'key': 'Escape'}, frames=3)
    e.settle(3)


def screen_px(rs, k):
    """Marks in screen pixels: window pixels times the Windows scale the window runs at."""
    return {n: [round(c * k, 2) for c in r] for n, r in rs.items() if not n.startswith(VOLATILE)}


def snap(where):
    # the pointer off the panels, or a tooltip of whatever it rests on is in one shot and not the other
    v = ui().get('view_rect')
    if v:
        e.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 2}, frames=2)
    e.settle(8)
    time.sleep(0.3)
    u = ui()
    shot = e.shot(f'zoom_{where}')
    return {'rects': screen_px(u.get('rects') or {}, OS_SCALE), 'view': [round(c * OS_SCALE, 2) for c in (u.get('view_rect') or [0, 0, 0, 0])],
            'zoom': u.get('zoom'), 'shot': shot}


def open_settings():
    r = rects().get('top:settings')
    if r:
        e.click(centre(r), frames=8)
    else:
        e.inp({'key_down': 'Control'}, {'key': 'K'}, {'key_up': 'Control'}, frames=6)
        e.inp({'text': 'Настройки'}, {'wait': 4}, frames=4)
        e.inp({'key': 'Enter'}, frames=8)
    until(lambda: rects().get('set:ui_scale'), 10)
    e.mark('win:settings')
    return e.mark('set:ui_scale')


def close_settings():
    """The settings window's own close button: where a press at its title bar's right end lands."""
    w = e.mark('win:settings')
    if not w:
        return True
    z = ui().get('zoom') or 1.0
    for dx in (12, 16, 20, 24, 28):
        e.inp({'move': [w[2] - dx * z, w[1] + 13 * z]}, {'wait': 2}, frames=2)
        h = (ui().get('hit') or {}).get('click')
        if h and h[2] - h[0] <= 26 * z and h[3] - h[1] <= 26 * z:
            e.click(centre(h), frames=8)
            break
    else:
        esc(2)
    until(lambda: 'win:settings' not in rects(), 5)
    return 'win:settings' not in rects()


def rail():
    """The slider's rail: the widget a drag at the left end of its row takes."""
    r = rects()['set:ui_scale']
    e.inp({'move': [r[0] + 4, (r[1] + r[3]) / 2]}, {'wait': 2}, frames=2)
    h = (ui().get('hit') or {}).get('drag')
    return h


def x_of(rl, v):
    # egui: the handle's centre runs over the rail less a handle radius (rail height / 2.5) at each end
    hr = (rl[3] - rl[1]) / 2.5
    return rl[0] + hr + (v - 0.75) / (2.0 - 0.75) * (rl[2] - rl[0] - 2 * hr)


def drag_to(v):
    """The slider's handle pressed where it stands and let go at `v`: one change, applied on the release."""
    cur = ui().get('ui_scale') or 1.0
    rl = rail()
    if not e.check(rl is not None, f'the «Размер интерфейса» slider takes a drag: {rl}'):
        return False
    y = (rl[1] + rl[3]) / 2
    n0 = ui().get('zoom_changes') or 0
    e.inp({'move': [x_of(rl, cur), y]}, {'wait': 3}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [x_of(rl, v), y], 'frames': 10}}, {'wait': 3}, {'release': 'left'}, frames=6)
    until(lambda: abs((ui().get('zoom') or 0) - v) < 1e-3, 5)
    u = ui()
    e.check(abs((u.get('ui_scale') or 0) - v) < 1e-3 and abs((u.get('zoom') or 0) - v) < 1e-3, f'dragged to {v:.2f}: the setting is {u.get("ui_scale")}, the interface zoom {u.get("zoom")}')
    e.check((u.get('zoom_changes') or 0) - n0 == 1, f'one drag, one change of the zoom ({(u.get("zoom_changes") or 0) - n0})')
    return True


def without_warning(a, b):
    """The settings window warns about the size only when the setting is not 100 %, which under Windows scaling it
    is: the rows below the warning stand lower by its height. Those rows are taken back up by the one shift they all
    share, and the frames are compared above the warning."""
    w = 'settings:scale_warn'
    if (w in a['rects']) == (w in b['rects']):
        return a, b, None
    has, other = (a, b) if w in a['rects'] else (b, a)
    # the setting's own row holds the warning: it is taller, and what stands in it is centred anew
    wr = has['rects'][w]
    rr = has['rects'].get('settings:row:ui_scale', wr)
    span = (min(rr[1], wr[1]), max(rr[3], wr[3]))
    inrow = {n for n, r in has['rects'].items() if r[1] >= span[0] - 1 and r[3] <= span[1] + 1 and n in other['rects']}
    top = span[0]
    below = [n for n in set(has['rects']) & set(other['rects']) if has['rects'][n][1] > span[1] and n not in inrow]
    # the page list beside the rows stays where it is: the shift is the one the moved marks share
    dys = sorted(d for d in (has['rects'][n][1] - other['rects'][n][1] for n in below) if abs(d) > 1.0)
    dy = dys[len(dys) // 2] if dys else 0.0
    moved = {n: r for n, r in has['rects'].items() if n not in inrow}
    del moved[w]
    other = dict(other, rects={n: r for n, r in other['rects'].items() if n not in inrow})
    for n in below:
        r = moved[n]
        if abs(r[1] - other['rects'][n][1] - dy) <= 1.5:
            moved[n] = [r[0], r[1] - dy, r[2], r[3] - dy]
    has = dict(has, rects=moved)
    print(f'   the size warning shown on one side only: rows below it {dy:.1f} px lower, frames compared above y {top:.0f}', flush=True)
    return (has, other, top) if w in a['rects'] else (other, has, top)


def compare(a, b, what, tol=1.01):
    a, b, cut = without_warning(a, b)
    names = sorted(set(a['rects']) & set(b['rects']))
    only = sorted(set(a['rects']) ^ set(b['rects']))
    worst = sorted(((max(abs(x - y) for x, y in zip(a['rects'][n], b['rects'][n])), n) for n in names), reverse=True)
    bad = [(round(d, 2), n) for d, n in worst if d > tol]
    print(f'   {what}: {len(names)} marks in common, worst {worst[:3]}, only on one side {only[:10]}', flush=True)
    e.check(len(names) > 20 and not bad and len(only) <= max(2, len(names) // 20), f'{what}: {len(names)} marks within {tol} px of the Windows-scaled layout, off: {bad[:8]}, only on one side: {only[:8]}')
    dv = max(abs(x - y) for x, y in zip(a['view'], b['view']))
    e.check(dv <= tol, f'{what}: the 3D view is where the Windows-scaled one is (off by {dv:.2f} px)')
    return pixel_diff(a['shot'], b['shot'], b['view'], what, cut)


def pixel_diff(pa, pb, view, what, cut=None):
    """Share of screen pixels outside the 3D view that differ: the interface itself, drawn twice."""
    try:
        from PIL import Image, ImageChops
    except ImportError:
        print('NOTE no PIL: frames not compared', flush=True)
        return None
    a, b = Image.open(pa).convert('RGB'), Image.open(pb).convert('RGB')
    if a.size != b.size:
        e.check(False, f'{what}: the shots are the same size ({a.size} vs {b.size})')
        return None
    d = ImageChops.difference(a, b).convert('L').point(lambda v: 255 if v > 24 else 0)
    x0, y0, x1, y1 = (int(round(c)) for c in view)
    d.paste(0, (max(0, x0 + 2), max(0, y0 + 2), max(0, x1 - 2), max(0, y1 - 2)))
    # the status line holds live values: the busy spinner, the speed
    d.paste(0, (0, max(0, y1 + 2), a.size[0], a.size[1]))
    if cut is not None:
        d.paste(0, (0, int(cut), a.size[0], a.size[1]))
    n = sum(1 for v in d.getdata() if v)
    share = n / (a.size[0] * a.size[1] - max(0, x1 - x0) * max(0, y1 - y0))
    print(f'   {what}: {n} interface pixels differ ({share * 100:.3f} %)', flush=True)
    e.check(share < 0.003, f'{what}: the interface outside the 3D view looks as under Windows scaling ({share * 100:.3f} % of pixels differ)')
    return share


def ref_path(s):
    return os.path.join(REF, f'ref_{s}_{SIZE}.json')


def press_lands(where):
    """A press right after the change, with the mouse not moved: what egui takes it for is under the cursor."""
    u = ui()
    p = e.call(cmd='status').get('pointer')
    h = (u.get('hit') or {}).get('click')
    e.check(u.get('zoom_glitch_frames') == 0, f'{where}: no frame where egui put the pointer elsewhere than the cursor ({u.get("zoom_glitch_frames")})')
    if p and h:
        e.check(h[0] - 1 <= p[0] <= h[2] + 1 and h[1] - 1 <= p[1] <= h[3] + 1, f'{where}: what a press would take ({[round(c) for c in h]}) lies under the cursor {[round(c) for c in p]}')


if MODE == 'ref':
    main = snap(f'ref_main_{OS_SCALE}')
    open_settings()
    sett = snap(f'ref_settings_{OS_SCALE}')
    close_settings()
    json.dump({'main': main, 'settings': sett}, open(ref_path(OS_SCALE), 'w', encoding='utf-8'), ensure_ascii=False)
    e.check(len(main['rects']) > 20 and len(sett['rects']) > len(main['rects']), f'ref at Windows scale {OS_SCALE}: {len(main["rects"])} marks on the main screen, {len(sett["rects"])} with settings')
    sys.exit(1 if e.done() else 0)

if MODE == 'zoom':
    e.check(abs(OS_SCALE - 1.0) < 1e-6, 'the zoom run is at Windows scale 1.0')
    base = snap('z100_main')
    open_settings()
    base_set = snap('z100_settings')
    for v in (1.25, 1.5, 1.0):
        if not drag_to(v):
            break
        press_lands(f'at {v:.2f}')
        got_set = snap(f'z{int(v * 100)}_settings')
        close_settings()
        got = snap(f'z{int(v * 100)}_main')
        if v == 1.0:
            ref = {'main': base, 'settings': base_set}
        else:
            if not e.check(os.path.exists(ref_path(v)), f'the ref for {v} was written ({ref_path(v)})'):
                open_settings()
                continue
            ref = json.load(open(ref_path(v), encoding='utf-8'))
        compare(got, ref['main'], f'{v:.2f} main screen')
        compare(got_set, ref['settings'], f'{v:.2f} settings window')
        # the main screen is used at this size: a click on a menu opens it
        r = rects().get('menu:Вид')
        before = set(rects())
        e.click(centre(r), frames=6)
        e.check(len(set(rects()) - before) > 2, f'{v:.2f}: a click on «Вид» opens its menu')
        esc(2)
        open_settings()
    drag_to(1.5)
    close_settings()
    u = ui()
    e.check(abs((u.get('ui_scale') or 0) - 1.5) < 1e-3, f'left at 150 % for the restart ({u.get("ui_scale")})')
    e.call(cmd='input', steps=[{'wait': 30}])
    time.sleep(2)
    sys.exit(1 if e.done() else 0)

if MODE == 'restart':
    u = ui()
    e.check(abs((u.get('ui_scale') or 0) - 1.5) < 1e-3 and abs((u.get('zoom') or 0) - 1.5) < 1e-3, f'after a restart the editor opens at 150 %: setting {u.get("ui_scale")}, zoom {u.get("zoom")}')
    got = snap('restart150_main')
    open_settings()
    got_set = snap('restart150_settings')
    if e.check(os.path.exists(ref_path(1.5)), 'the ref for 1.5 was written'):
        ref = json.load(open(ref_path(1.5), encoding='utf-8'))
        compare(got, ref['main'], 'restart 1.50 main screen')
        compare(got_set, ref['settings'], 'restart 1.50 settings window')
    drag_to(1.0)
    close_settings()
    sys.exit(1 if e.done() else 0)
