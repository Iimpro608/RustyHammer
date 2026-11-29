"""The «Как в игре» views show the light the map itself sets, not a forced night.

In the fast game view, on open ground:
1. the light_environment's brightness (the fourth number of _light and _ambient) changes the picture:
   three times the brightness gives a clearly brighter frame;
2. without a light_environment the game has no sun and no ambient: the view drops to local lights;
3. «Ночь» (N) is refused in the game views and still works in «Ровный свет».
Edits are made with `set` / `delete` (setup); the frames come from window shots.

Sandbox as light_matrix.py (WF_SB / WF_PORT / WF_EXE)."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np
from sb8lib import check, FAILS
import light_matrix as lm

# open ground near the hamlet, away from fires
CAM = dict(pos=[4100, 600, 400], ang=[30, 45])


def mean(r, name):
    p, img = r.frame(name)
    # the ground under the light panel: the strip above it holds sky, trees and the editor's icons
    v = r.e.ui().get('view_rect') or [88, 38, 1246, 872]
    panel = r.e.rect('light:mode')
    y0 = int(panel[3]) + 60 if panel else int((v[1] + v[3]) / 2)
    return p, float(img[y0:int(v[3]) - 4, int(v[0]) + 4:int(v[2]) - 4].mean())


def main():
    r = lm.Run('ldn')
    e = r.e
    try:
        le = e.call(cmd='list', **{'class': 'light_environment', 'limit': 5}).get('entities', [])
        check(len(le) == 1, f'one light_environment: {len(le)}')
        lid = le[0]['id']
        r.mode(1)
        e.call(cmd='camera', **CAM)
        p0, m0 = mean(r, 'base')
        env0 = r.env()
        e.call(cmd='set', ids=[lid], kv={'_light': '170 185 215 540', '_ambient': '105 120 150 150'})
        time.sleep(1)
        p1, m1 = mean(r, 'bright')
        env1 = r.env()
        print('mean', round(m0, 1), '->', round(m1, 1), env0.get('moon'), '->', env1.get('moon'))
        check(m1 > m0 * 1.25, f'three times the light_environment brightness brightens the game view: {m0:.1f} -> {m1:.1f} ({p0}, {p1})')
        e.call(cmd='undo')
        e.call(cmd='delete', ids=[lid])
        time.sleep(1)
        p2, m2 = mean(r, 'no_sun')
        env2 = r.env()
        print('without light_environment:', round(m2, 1), env2.get('moon'), env2.get('ambient'))
        check(m2 < m0 * 0.6 and (env2.get('moon') or [0])[:3] == [0, 0, 0], f'without a light_environment no sun and no ambient: {m0:.1f} -> {m2:.1f}, moon {env2.get("moon")} ({p2})')
        e.call(cmd='undo')
        # the sky cover is recomputed for geometry and roofing props, not for atmosphere edits
        log = f'{lm.W}/{r.tag}.err'
        n0 = open(log, encoding='utf-8', errors='replace').read().count('крыши над землёй: пересчёт')
        for b in (300, 400, 500):
            e.call(cmd='set', ids=[lid], kv={'_light': f'170 185 215 {b}'})
            time.sleep(0.2)
        time.sleep(2)
        r.settle()
        n1 = open(log, encoding='utf-8', errors='replace').read().count('крыши над землёй: пересчёт')
        check(n1 == n0, f'light_environment edits keep the sky cover: recomputed {n1 - n0} times')
        for _ in range(3):
            e.call(cmd='undo')
        tent = next((x for x in e.call(cmd='list', **{'class': 'prop_static', 'limit': 20000}).get('entities', []) if 'tent' in (x.get('model') or '').lower()), None)
        if tent:
            e.call(cmd='move', ids=[tent['id']], delta=[0, 0, -5000])
            time.sleep(2)
            r.settle()
            n2 = open(log, encoding='utf-8', errors='replace').read().count('крыши над землёй: пересчёт')
            check(n2 > n1, f'moving a tent recomputes the sky cover: {n2 - n1}')
            e.call(cmd='undo')
        # N: refused in the game view, works in the flat one
        n0 = r.env().get('night_choice')
        e.key('n', frames=6)
        check(r.env().get('night_choice') == n0, 'N does nothing in the game view')
        r.mode(0)
        e.key('n', frames=6)
        check(r.env().get('night_choice') != n0, f'N switches «Ночь» in «Ровный свет»: {n0} -> {r.env().get("night_choice")}')
        e.key('n', frames=6)
    finally:
        r.stop()


if __name__ == '__main__':
    main()
    print('ALL OK' if not FAILS else f'{len(FAILS)} FAILED')
    sys.exit(1 if FAILS else 0)
