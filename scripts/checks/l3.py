"""Light views through input: Ровный / Как в игре (быстро) / запечённый, the «Освещённость» overlay, frame time in each."""
import json, os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

s = json.load(open(W + '/settings.json', encoding='utf-8'))
s['background_fps'] = 0
s['vsync'] = False
json.dump(s, open(W + '/settings.json', 'w', encoding='utf-8'), indent=1)

e = Ed('l3')


def light():
    return e.call(cmd='status').get('light') or {}


def frame(sec=4):
    e.settle(10)
    xs = []
    t0 = time.time()
    while time.time() - t0 < sec:
        st = e.call(cmd='status')
        if st.get('frame_ms'):
            xs.append(st['frame_ms'])
        time.sleep(0.25)
    xs.sort()
    return xs[len(xs) // 2] if xs else None


try:
    e.wait_loaded()
    e.settle(30)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    r = None
    for _ in range(30):
        r = e.rect('light:mode')
        if r:
            break
        e.settle(10)
    check(r is not None, f'light switch on screen: {r}')

    def seg(k):
        q = e.rect('light:mode')
        w = (q[2] - q[0]) / 3
        return [q[0] + w * (k + 0.5), (q[1] + q[3]) / 2]
    base = frame()
    check(light().get('mode') == 'Ровный свет', f'starts flat: {light().get("mode")}, frame {base} ms')
    e.shot('flat')
    res = {'flat': base}
    for k, name, want in [(1, 'fast', 'Как в игре (быстро)'), (2, 'baked', 'Как в игре (запечённый)')]:
        e.click_at(*seg(k), frames=10)
        t0 = time.time()
        while time.time() - t0 < 120:
            l = light()
            if l.get('mode') == want and ('читаю' not in (l.get('status') or '')) and 'раскладываю' not in (l.get('status') or ''):
                break
            time.sleep(0.5)
        l = light()
        ms = frame()
        res[name] = ms
        check(l.get('mode') == want and not l.get('error'), f'{name}: mode={l.get("mode")} status={l.get("status")} error={l.get("error")} frame {ms} ms')
        print(e.shot(name))
        # overlay on, then off
        e.click('light:overlay', frames=10)
        ov = light().get('overlay')
        ms2 = frame(2)
        check(ov is True, f'{name}: overlay on ({ms2} ms)')
        print(e.shot(name + '_overlay'))
        e.click('light:overlay', frames=10)
        check(light().get('overlay') is False, f'{name}: overlay off')
    if 'baked' in res:
        check('сверено с игрой' in (light().get('status') or ''), f'baked view says how it compares with the game: {light().get("status")}')
    # the light check window (probe, darkest places): opens and the editor keeps answering
    e.click('light:check', frames=10)
    time.sleep(5)
    e.settle(10)
    print(e.shot('check_window'))
    check(e.proc.poll() is None and e.call(cmd='status')['loaded'], 'light check window opens, editor alive')
    e.click('light:check', frames=6)
    e.click_at(*seg(0), frames=10)
    check(light().get('mode') == 'Ровный свет', 'back to flat')
    res['flat_again'] = frame()
    print('frame ms:', res)
    check(all(v is not None and v < 50 for v in res.values()), f'frame time sane (<50 ms) in every view: {res}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
