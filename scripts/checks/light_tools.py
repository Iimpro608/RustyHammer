"""Light tools through input: fire and sprite glows with the exposure, the «Проверка света» window (probe,
darkest places, lights that light nothing), «Глазами игрока», «Звук окружения» (listen here, zones on
the ground). Sound volume 0. Sandbox as light_matrix.py (WF_SB / WF_PORT / WF_EXE)."""
import json, math, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import sb8lib
from sb8lib import check, FAILS
import light_matrix as lm

e = None


def st():
    return e.call(cmd='status')


def wait(cond, limit=180, step=0.5):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = cond()
        if v:
            return v
        time.sleep(step)
    return None


def cam():
    c = st().get('camera') or {}
    return c.get('pos') or c.get('position')


def main():
    global e
    os.environ['WF_SOUND_VOLUME'] = '0'
    r = lm.Run('lt')
    e = r.e
    try:
        # ---- glows and exposure
        fires = e.call(cmd='list', **{'class': 'env_fire', 'limit': 300})
        fl = [x for x in fires.get('entities', []) if x['class'] == 'env_fire']
        check(len(fl) > 0, f'env_fire on the map: {len(fl)}')
        c0 = lm.CAM['pos']
        f = min(fl, key=lambda x: math.dist(x['origin'], c0))
        at = f['origin']
        e.call(cmd='camera', pos=[at[0] - 260, at[1] - 260, at[2] + 120], ang=[18, 45])
        r.settle()
        print(e.shot('fire_flat'))
        r.mode(1)
        r.settle()
        l = r.light()
        check(l.get('glows', 0) > 0, f'fast view draws glows: {l.get("glows")}, exposure {l.get("exposure"):.3f}')
        near_exp = l.get('exposure')
        print(e.shot('fire_fast'))
        r.overlay()
        r.settle()
        check(r.light().get('glows') == 0, f'overlay hides the glows: {r.light().get("glows")}')
        r.overlay()
        r.settle()
        check(r.light().get('glows') == l.get('glows'), f'overlay off brings them back: {r.light().get("glows")}')
        r.mode(0)
        r.settle()
        check(r.light().get('glows') == 0, 'flat view has no glows')
        r.mode(1)
        # the map's env_tonemap_controller allows 0.8-1.2 and the aim is 2/level: at night it sits at the top
        e.call(cmd='camera', pos=[at[0] + 48, at[1] + 48, at[2] + 64], ang=[10, 225])
        r.settle()
        near_exp = r.light().get('exposure')
        print(e.shot('fire_close'))
        e.call(cmd='camera', pos=[-11264, -4608, 200], ang=[10, 23])
        r.settle()
        far_exp = r.light().get('exposure')
        check(0.8 - 1e-3 <= near_exp <= 1.2 + 1e-3 and 0.8 - 1e-3 <= far_exp <= 1.2 + 1e-3, f'exposure by the fire {near_exp:.3f}, in the open field {far_exp:.3f}')
        print(e.shot('field_fast'))

        # ---- light check window
        e.call(cmd='camera', **lm.CAM)
        r.settle()
        e.click('light:check', frames=8)
        check(st().get('light_check', {}).get('open'), 'check window opens from the bar')
        e.click('light:probe', frames=6)
        v = e.ui()['view_rect']
        e.inp({'move': [(v[0] + v[2]) / 2 - 150, (v[1] + v[3]) / 2 + 150]}, {'wait': 4}, frames=8)
        pr = st()['light_check'].get('probe_reading')
        check(pr is not None and pr['surface'] > 0, f'probe under the cursor reads: {pr}')
        print(e.shot('probe'))
        e.click('light:dark', frames=8)
        d = wait(lambda: (lambda c: c.get('dark') if not c.get('dark_busy') else None)(st()['light_check']), 300)
        check(d and d['samples'] > 0 and d['spots'], f'darkest places: {d and d["samples"]} samples, dark {d and d["dark"]}, first {d and d["spots"][:1]}')
        print(e.shot('dark_list'))
        if d and d['spots']:
            wait(lambda: e.rect('light:dark:0'), 10)
            e.click('light:dark:0', frames=10)
            p = cam()
            s0 = d['spots'][0]['feet']
            check(p and abs(p[0] - s0[0]) < 2 and abs(p[1] - s0[1]) < 2 and abs(p[2] - s0[2] - 64) < 2, f'«Встать» puts the camera at eye height over the spot: {p} vs {s0}')
            print(e.shot('dark_spot'))
        e.click('light:bad', frames=8)
        b = wait(lambda: (lambda c: c.get('bad') if not c.get('bad_busy') and c.get('bad') is not None else None)(st()['light_check']), 300)
        check(b is not None, f'lights that light nothing: {len(b) if b is not None else None}: {json.dumps(b[:3], ensure_ascii=False) if b else b}')
        if b:
            wait(lambda: e.rect('light:bad:0'), 10)
            e.click('light:bad:0', frames=10)
            sel = st().get('selection') or []
            check(b[0]['id'] in sel, f'its button selects light {b[0]["id"]}: selection {sel[:5]}')
            print(e.shot('bad_select'))
        e.click('light:check', frames=6)

        # ---- player's eyes
        e.call(cmd='camera', pos=[c0[0], c0[1], c0[2] + 400], ang=[5, 45])
        r.settle()
        e.click('light:eyes', frames=10)
        ey = st()['eyes']
        p = cam()
        check(ey['on'] and ey['feet_z'] is not None, f'eyes on: {ey}')
        if ey['feet_z'] is not None:
            check(abs(p[2] - (ey['feet_z'] + 64)) < 1, f'camera at eye height: z {p[2]:.1f}, feet {ey["feet_z"]:.1f}')
        print(e.shot('eyes'))
        z0 = p[2]
        v = e.ui()['view_rect']
        mid = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
        e.inp({'move': mid}, {'press': 'right'}, {'key_down': 'w'}, {'wait': 90}, {'key_up': 'w'}, {'release': 'right'}, frames=10)
        ey2 = st()['eyes']
        p2 = cam()
        moved = math.dist(p[:2], p2[:2])
        check(moved > 50 and abs(p2[2] - (ey2['feet_z'] + 64)) < 1, f'walking keeps eye height: moved {moved:.0f}, z {z0:.1f} -> {p2[2]:.1f}, feet {ey2["feet_z"]:.1f}')
        print(e.shot('eyes_walked'))
        e.click('light:eyes', frames=8)
        check(not st()['eyes']['on'], 'eyes off by the same button')

        # ---- soundscapes
        e.call(cmd='camera', **lm.CAM)
        r.settle()
        e.click('listen:open', frames=8)
        e.click('listen:here', frames=10)
        ls = wait(lambda: (lambda x: x if x.get('current') else None)(st()['listen']), 20) or st()['listen']
        check(ls['here'] and ls['volume'] == 0, f'listen here on, volume {ls["volume"]}')
        check(ls.get('current') is not None, f'soundscape at the hamlet: {ls.get("current")}, in range {ls.get("in_range")}, loops {ls.get("players")}, random {ls.get("random_parts")}, error {ls.get("error")}')
        e.click('listen:zones', frames=8)
        z = wait(lambda: (lambda x: x['zones'] if x.get('zones') and not x.get('zones_busy') else None)(st()['listen']), 300)
        check(z and z['samples'] > 0, f'zones: {json.dumps(z, ensure_ascii=False)[:400] if z else z}')
        r.settle()
        print(e.shot('zones'))
        if z and z['gaps']:
            wait(lambda: e.rect('listen:gap:0'), 10)
            e.click('listen:gap:0', frames=12)
            time.sleep(1)
            ls2 = st()['listen']
            check(not ls2['in_range'], f'at a gap no soundscape is in range: current {ls2.get("current")}, in range {ls2["in_range"]}')
            print(e.shot('zones_gap'))
        if z and z['contested']:
            wait(lambda: e.rect('listen:contested:0'), 10)
            e.click('listen:contested:0', frames=12)
            time.sleep(1)
            print('contested place:', st()['listen'].get('current'), e.shot('zones_contested'))
        e.click('listen:here', frames=8)
        check(st()['listen']['players'] == 0, 'listen off stops every loop')
    finally:
        r.stop()
    print('ALL OK' if not FAILS else f'{len(FAILS)} FAILED')
    sys.exit(1 if FAILS else 0)


if __name__ == '__main__':
    main()
