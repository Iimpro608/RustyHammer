"""A block's side grip held down through Ctrl+Tab does nothing to either map. A and B are copies of one map, so
B has a block with the very id the drag holds on A. First the same drag without a switch moves the side (the
press really takes the grip) and is undone; then the drag is held, Ctrl+Tab brings B, the button is let go:
B stays clean with an empty undo list and its file as it was, and A comes back without the drag in it.
usage: tabs_drag.py [scale] [simple]   (without simple: «Полный»)"""
import hashlib, os, re, shutil, sys, time
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
simple = 'simple' in sys.argv[2:]
tag = 'tabsdrag_' + scale.replace('.', '') + ('_s' if simple else '_f')
A = f'{W}/maps/{tag}_a.vmf'
B = f'{W}/maps/{tag}_b.vmf'
install_copy()
shutil.rmtree(W + '/tabs', ignore_errors=True)
if os.path.exists(W + '/settings.json'):
    os.remove(W + '/settings.json')
shutil.copy2(TESTMAP, A)
shutil.copy2(TESTMAP, B)


def sha(p):
    return hashlib.sha256(open(p, 'rb').read()).hexdigest()


def plain_block(path):
    """A world block of the map that is neither ground nor a tool brush."""
    t = open(path, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    w = re.search(r'^world\n\{\n(.*?)^\}\n', t, re.M | re.S).group(1)
    for m in re.finditer(r'^\tsolid\n\t\{\n(.*?)^\t\}\n', w, re.M | re.S):
        body = m.group(1)
        mats = re.findall(r'"material" "([^"]+)"', body)
        if 'dispinfo' not in body and mats and not any(x.upper().startswith('TOOLS/') for x in mats):
            return int(re.match(r'\t\t"id" "(\d+)"', body).group(1))
    return None


def same(a, b):
    return bool(a) and bool(b) and os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


def on_screen(path, timeout=180):
    t0 = time.time()
    while time.time() - t0 < timeout:
        ok, s = ed.try_call(cmd='status')
        if ok and s.get('loaded') and same(s.get('file'), path):
            ed.settle(6)
            return s
        time.sleep(0.2)
    raise RuntimeError(f'{path} did not come on screen')


def grips():
    """Side grips a press can reach: one under a card or a panel (the weather offer at a larger scale) is left out."""
    rs = ed.ui().get('rects') or {}
    out = {}
    for k, v in rs.items():
        if not k.startswith('grip:'):
            continue
        c = centre(v)
        if not any(r[0] <= c[0] <= r[2] and r[1] <= c[1] <= r[3] for n, r in rs.items() if n != 'view' and not n.startswith('grip:')):
            out[k] = v
    return out


def centre(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def pick(bid):
    no = ed.rect('daylight:offer_no')
    if no:
        # the weather offer stands over the middle of the view at a larger scale
        ed.click_at(*centre(no), frames=6)
    ed.call(cmd='brush', op='select', brush=bid)
    ed.call(cmd='focus', ids=[bid])
    ed.settle(12)
    v = ed.ui().get('view_rect')
    ed.inp({'move': [v[0] + 40, v[3] - 40]}, {'wait': 3}, frames=6)
    end = time.time() + 10
    while time.time() < end and not grips():
        time.sleep(0.2)
    return grips()


ed = None
try:
    bid = plain_block(A)
    check(bid is not None, f'a plain block in both maps ({bid})')
    ed = Ed(tag, {'WF_SCALE': scale, 'WF_MAPS_DIR': W + '/maps', 'WF_WINDOW': '1280x800'}, args=(A,))
    ed.wait_loaded()
    on_screen(A)
    if not simple:
        ed.call(cmd='settings', set={'simple': False})
    ed.call(cmd='app', op='dialog_result', kind='open', path=B)
    on_screen(B)
    ed.call(cmd='tabs', op='switch', path=A)
    on_screen(A)
    b0 = sha(B)

    g = pick(bid)
    check(len(g) >= 1, f'the block on A shows a side grip in the open ({sorted(g)})')
    k = sorted(g)[0]
    t = centre(g[k])
    # without a switch the drag moves the side
    ed.inp({'move': t}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [t[0] + 40, t[1] - 40], 'frames': 12}}, {'wait': 3}, {'release': 'left'}, frames=12)
    ed.settle(6)
    s = ed.call(cmd='status')
    check(s['unsaved'] and s['undo'] >= 1, f'the same drag without a switch changes A ({s["undo"]} steps)')
    ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    ed.settle(6)
    check(not ed.call(cmd='status')['unsaved'], 'undone: A as on disk')

    # the drag held through Ctrl+Tab
    g = pick(bid)
    t = centre(g[k])
    ed.inp({'move': t}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': [t[0] + 40, t[1] - 40], 'frames': 12}}, {'wait': 3}, frames=6)
    check(ed.ui().get('grip_drag') is not None, 'the second press holds the grip before the switch')
    ed.inp({'key_down': 'Control'}, {'key': 'Tab'}, {'key_up': 'Control'}, frames=4)
    on_screen(B)
    check(ed.ui().get('grip_drag') is None, 'with B on screen nothing of A is held any more')
    ed.inp({'move': [t[0] + 60, t[1] - 60]}, {'wait': 3}, {'release': 'left'}, frames=12)
    ed.settle(8)
    s = ed.call(cmd='status')
    check(not s['unsaved'] and s['undo'] == 0, f'letting go on B changes nothing there (unsaved {s["unsaved"]}, {s["undo"]} steps)')
    ed.shot('b_after_release')
    ed.call(cmd='save')
    check(sha(B) == b0, 'B saved is as it was on disk')
    ed.call(cmd='tabs', op='switch', path=A)
    s = on_screen(A)
    check(not s['unsaved'], f'A came back without the held drag in it (unsaved {s["unsaved"]})')
    ed.shot('a_back')
except Exception as e:
    check(False, f'run broke: {e!r}')
finally:
    if ed:
        ed.stop()
print('FAILED:' if FAILS else 'ALL OK', len(FAILS))
sys.exit(1 if FAILS else 0)
