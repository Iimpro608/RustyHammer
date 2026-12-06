"""The limits meter on the widest map: a «Новая карта» of the largest size no longer opens near full. Every limit but
«Место вширь» stays well under its ceiling, the status bar names the fullest real one, the ground's card says how
much more ground fits and where it would go, and a draft build agrees: its lighting is far from the engine's.

usage: tiers_meter.py   env TER_SB (sandbox), TER_EXE (editor), TER_PORT, TER_SCALE (UI scale)"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from tierlib import *  # noqa: F401,F403
import newmap_bsp as B

MAPS = W + '/maps'
scale = float(os.environ.get('TER_SCALE') or 1)
tag = f'tme{int(scale * 100)}'

os.makedirs(SHOTS, exist_ok=True)
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
if os.path.exists(f'{W}/settings.json'):
    os.remove(f'{W}/settings.json')
e = Ed(tag, extra_env={'WF_MAPS_DIR': MAPS, 'WF_WINDOW': '1280x800'}, args=('--start',))
try:
    e.settle(5)
    e.call(cmd='new_map', name='край', width=31744, length=31744, ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 6:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(10)
    calm(e)
    MAP['path'] = e.call(cmd='app', op='state').get('map')
    lim = e.call(cmd='limits', refresh=True)
    rows = {r['id']: r for r in lim['limits']}
    pct = {k: r['percent'] for k, r in rows.items() if r['percent'] is not None}
    print('percent', pct)
    real = {k: v for k, v in pct.items() if k != 'extents'}
    check(max(real.values()) < 50, f'no real limit is near full on the widest map: {max(real, key=real.get)} {max(real.values())}%')
    check(rows['lighting']['estimate'] is not None and rows['lighting']['percent'] < 50, f'the lighting is counted before a build: {rows["lighting"]["percent"]}%')
    check(rows['extents']['level'] == 'close' and 'extents' not in lim['over'], f'«Место вширь» is close, not over: {rows["extents"]["level"]}')
    chip = rects(e).get('status:limits')
    check(chip is not None, 'the status bar shows the limits chip')
    print(e.shot('chip'))
    click(e, 'status:limits', frames=10)
    e.settle(6)
    check(wait_rect(e, 'limits:wide', 4) is not None, 'the window explains the width in words')
    print(e.shot('window'))
    # Esc does not close this window; at bigger letters it covers the ground the next click aims at
    e.call(cmd='limits', open=False)
    e.settle(6)
    check(wait_rect(e, 'limits:wide', 1) is None, 'the window is closed again')

    e.call(cmd='camera', pos=[0, -20000, 9000], ang=[30, 90])
    e.settle(10)
    s = take_ground(e, (0, -12000, 0))
    room = s.get('room') or ''
    check('можно добавить ещё' in room.lower() and 'ярус' in room, f'the card says what still fits: {room}')
    print(e.shot('room'))

    # a spawn so it builds, then a draft build
    e.call(cmd='place', **{'class': 'info_player_start'}, pos=[0, 0, 16], ground=True)
    save(e)
    to_select(e)
    click(e, 'tool:Собрать', frames=10)
    click(e, 'build:mode:draft', frames=4)
    click(e, 'build:go', frames=10)
    job = {}
    t0 = time.time()
    while time.time() - t0 < 1800:
        job = e.call(cmd='compile', op='status').get('job') or {}
        if job and not job.get('running', True):
            break
        time.sleep(2)
    check(job.get('exit') == 0 and not job.get('error'), f'draft build ({ {k: job.get(k) for k in ("exit", "error", "why")} })')
    out = (job.get('finished') or {}).get('out')
    if out and os.path.exists(out):
        b = B.read(out)
        lit = max(b['lighting_ldr'], b['lighting_hdr'])
        top = rows['lighting']['limit']
        check(b['dispinfo'] == 3844 and lit < top // 2, f'BSP: {b["dispinfo"]} squares, lighting {lit} bytes of {top}')
        est = rows['lighting']['estimate']
        check(abs(est - lit) <= 0.15 * lit, f'the estimate before the build is within 15 % of the built lighting: {est:.0f} vs {lit}')
    else:
        check(False, f'the built map is there ({out})')
finally:
    e.stop()
finish()
