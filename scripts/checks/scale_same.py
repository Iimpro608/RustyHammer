"""At 100 % the interface must stay as it was: the same screens, shot by the same input, from two builds.

`shoot` shows the main screen, the top menus, the cards of a few tools and the settings, and saves each frame;
`compare <dir A> <dir B>` then counts the pixels that differ outside the 3D view (the view itself is a live
picture: water, sky and the time of day move between two runs).

usage: scale_same.py shoot            (env WF_PORT, WF_SHOTS, WF_TAG; on a sandbox's map, WF_SCALE unset)
       scale_same.py compare A B      (prints a line per frame and FAIL when one differs)
"""
import json, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

# a pixel counts as changed past this difference in any channel: the PNGs are lossless, but the caret and the
# frames-per-second counter blink
TOL = 24
# share of changed pixels outside the view a frame may have (the clock and the counter in the status line)
SHARE = 0.002


def shoot():
    from uxlib import Ed, centre
    e = Ed()
    e.sock.settimeout(120)
    e.wait_loaded()
    e.settle(20)
    e.call(cmd='settings', set={'simple': False})
    e.call(cmd='camera', pos=[-8176, 12108, 1500], ang=[70, 90])
    e.settle(30)
    # the pointer away from every control: a hover would differ
    e.inp({'move': [2, 300]}, frames=6)
    shots = {}

    def grab(name):
        e.settle(12)
        time.sleep(0.4)
        shots[name] = {'png': e.shot(f'same_{name}'), 'view': e.ui().get('view_rect')}

    grab('main')
    for m in ('Файл', 'Места', 'Вид', '2D'):
        r = (e.ui().get('rects') or {}).get(f'menu:{m}')
        if not r:
            continue
        e.click(centre(r), frames=6)
        e.inp({'move': [2, 300]}, frames=4)
        grab(f'menu_{m}')
        e.inp({'key': 'Escape'}, frames=4)
    for i in range(2, 6):
        e.inp({'key_down': 'Alt'}, {'key': str(i)}, {'key_up': 'Alt'}, frames=8)
        e.inp({'move': [2, 300]}, frames=4)
        grab(f'mode_{i}')
    e.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=8)
    r = (e.ui().get('rects') or {}).get('top:settings')
    if r:
        e.click(centre(r), frames=8)
        e.inp({'move': [2, 300]}, frames=4)
        grab('settings')
        e.inp({'key': 'Escape'}, frames=4)
    json.dump(shots, open(os.path.join(os.environ.get('WF_SHOTS', '.'), f"same_{os.environ.get('WF_TAG', 'x')}.json"), 'w'), indent=1)
    print('shot', len(shots), 'frames', flush=True)
    return 0


def compare(a, b):
    from PIL import Image, ImageChops
    ja = json.load(open(a))
    jb = json.load(open(b))
    bad = 0
    for name, sa in ja.items():
        sb = jb.get(name)
        if not sb:
            print(f'FAIL {name}: only in {a}')
            bad += 1
            continue
        ia, ib = Image.open(sa['png']).convert('RGB'), Image.open(sb['png']).convert('RGB')
        if ia.size != ib.size:
            print(f'FAIL {name}: sizes {ia.size} and {ib.size}')
            bad += 1
            continue
        d = ImageChops.difference(ia, ib).convert('L').point(lambda v: 255 if v > TOL else 0)
        if sa.get('view'):
            # the view in window pixels, the shot in screen pixels: at 100 % they are one
            v = [round(x) for x in sa['view']]
            d.paste(0, (v[0] + 2, v[1] + 2, v[2] - 2, v[3] - 2))
            # the status line under the view holds live values: the busy spinner, the speed, the share of limits
            d.paste(0, (0, v[3] + 2, ia.size[0], ia.size[1]))
        n = sum(1 for p in d.getdata() if p)
        share = n / (ia.size[0] * ia.size[1])
        ok = share <= SHARE
        bad += not ok
        print(f"{'ok  ' if ok else 'FAIL'} {name}: {n} pixels differ outside the view ({share:.4%})" + ('' if ok else f', box {d.getbbox()}'))
    print('FAILS:', bad)
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(compare(sys.argv[2], sys.argv[3]) if sys.argv[1] == 'compare' else shoot())
