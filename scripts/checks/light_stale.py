"""Worker results that belong to an earlier state must not be shown (review N16).

1. A build's light read for map A never lands on map B opened while it was being read: «Как в игре
   (запечённый)» is picked through the light bar and a plain VMF is opened at once; the editor log after
   the plain map opened may not report A's light as read.
2. Moving a big prop that roofs the ground (a tent) must uncover that ground in «Как в игре (быстро)»:
   the probe under the cursor where the tent stood is compared with open ground next to it.

Sandbox as light_matrix.py (WF_SB / WF_PORT / WF_EXE)."""
import math, os, re, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from sb8lib import check, FAILS
import light_matrix as lm


def log_text(r):
    p = f'{lm.W}/{r.tag}.err' if hasattr(r, 'tag') else None
    for c in (p, f'{lm.W}/lst_race.err'):
        if c and os.path.exists(c):
            return open(c, encoding='utf-8', errors='replace').read()
    return ''


def race():
    plain = lm.W + '/plain/lm_plain.vmf'
    lm.plain_vmf(plain)
    r = lm.Run('lst_race')
    try:
        r.mode(1)
        r.settle()
        # the bar click starts reading the build; the plain map opens before it can finish
        rect = r.e.rect('light:mode')
        w = (rect[2] - rect[0]) / 3
        r.e.inp({'move': [rect[0] + w * 2.5, (rect[1] + rect[3]) / 2]}, {'wait': 1}, {'click': 'left'}, frames=1)
        busy = [r.e.call(cmd='status').get('light', {}) for _ in range(1)][0]
        print('after the click:', busy.get('mode'), 'busy', busy.get('busy'), 'bsp', busy.get('bsp'))
        r.e.call(cmd='open', path=plain)
        bad = []
        t0 = time.time()
        while time.time() - t0 < 12:
            st = r.e.call(cmd='status')
            l = st.get('light') or {}
            doc = str(st.get('map') or st.get('path') or st.get('doc') or '')
            if 'lm_plain' in doc and l.get('bsp'):
                bad.append(l['bsp'])
            time.sleep(0.03)
        time.sleep(1)
        txt = open(f'{lm.W}/lst_race.err', encoding='utf-8', errors='replace').read()
        after = txt.split('lm_plain.vmf', 1)[1] if 'lm_plain.vmf' in txt else ''
        read_after = 'свет сборки прочитан' in after
        dropped = 'отброшен' in after
        print('log after the plain map opened:', [x for x in after.splitlines() if 'свет сборки' in x][:4])
        check(not bad and not read_after, f'map A\'s build light never shown on the plain map: status samples {len(bad)} {bad[:1]}, read after open {read_after}, dropped {dropped}')
        print(r.e.shot('race'))
    finally:
        r.stop()


def sky():
    r = lm.Run('lst_sky')
    e = r.e
    try:
        ents = e.call(cmd='list', **{'class': 'prop_static', 'limit': 20000}).get('entities', [])
        tents = [x for x in ents if 'tent' in (x.get('model') or '').lower()]
        check(len(tents) > 0, f'tents on the map: {len(tents)} {sorted({t["model"] for t in tents})[:4]}')
        r.mode(1)
        probes = []
        for t in tents[:12]:
            at = t['origin']
            e.call(cmd='camera', pos=[at[0], at[1], at[2] + 600], ang=[89, 0])
            r.settle()
            v = e.ui()['view_rect']
            mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
            if not (st := e.call(cmd='status')).get('light_check', {}).get('open'):
                e.click('light:check', frames=8)
            if not e.call(cmd='status')['light_check'].get('probe'):
                e.click('light:probe', frames=6)
            # move the tent far away, then read the ground where it stood and open ground 300 units off
            e.call(cmd='move', ids=[t['id']], delta=[0, 0, -5000])
            time.sleep(3)
            r.settle()
            e.inp({'move': mid}, {'wait': 6}, frames=8)
            under = (e.call(cmd='status')['light_check'].get('probe_reading') or {}).get('surface')
            e.call(cmd='camera', pos=[at[0] + 300, at[1], at[2] + 600], ang=[89, 0])
            r.settle()
            e.inp({'move': [mid[0], mid[1] + 1]}, {'wait': 6}, frames=8)
            open_ = (e.call(cmd='status')['light_check'].get('probe_reading') or {}).get('surface')
            e.call(cmd='move', ids=[t['id']], delta=[0, 0, 5000])
            probes.append((t['id'], t['model'], under, open_))
            print('tent', t['id'], t['model'], 'under', under, 'open', open_)
            if under is not None and open_ and under < 0.5 * open_:
                e.call(cmd='camera', pos=[at[0], at[1], at[2] + 600], ang=[89, 0])
                e.call(cmd='move', ids=[t['id']], delta=[0, 0, -5000])
                time.sleep(3)
                r.settle()
                print(e.shot('sky_stale'))
                break
        worst = min((p for p in probes if p[2] is not None and p[3]), key=lambda p: p[2] / p[3], default=None)
        check(worst is not None and worst[2] >= 0.5 * worst[3], f'ground where a moved tent stood is lit like open ground: worst {worst}')
    finally:
        r.stop()


if __name__ == '__main__':
    only = sys.argv[1:] or ['race', 'sky']
    if 'race' in only:
        race()
    if 'sky' in only:
        sky()
    print('ALL OK' if not FAILS else f'{len(FAILS)} FAILED')
    sys.exit(1 if FAILS else 0)
