"""Build branch through input: limits window, «Собрать» dialog (defaults off), draft and area builds into the sandbox out dir, cancel."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed('b2')


def bs():
    return e.call(cmd='compile', op='status')


def wait_job(limit=900):
    t0 = time.time()
    while time.time() - t0 < limit:
        j = bs().get('job') or {}
        if j and not j.get('running'):
            return j, time.time() - t0
        time.sleep(1)
    return bs().get('job'), time.time() - t0


try:
    e.wait_loaded()
    e.settle(20)
    game_maps = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod/maps/rp_wf_edit.bsp'
    before = os.path.getmtime(game_maps) if os.path.exists(game_maps) else None

    # limits window from the status bar
    for _ in range(30):
        if e.rect('status:limits'):
            break
        e.settle(10)
    r = e.rect('status:limits')
    check(r is not None, f'limits chip in the status bar: {r}')
    if r:
        e.click('status:limits', frames=8)
        lim = e.call(cmd='limits')
        print('limits:', str(lim)[:400])
        check(lim.get('open') is True or lim.get('window') is True or 'rows' in lim, 'limits window opened by the chip')
        print(e.shot('limits'))
        e.call(cmd='limits', open=False)
        e.settle(4)

    # build dialog from the strip button
    e.click('tool:Собрать', frames=8)
    s = bs()
    check(s['dialog'] and s['install'] is False and s['launch'] is False and s['gentle'] is False, f"dialog open, nothing ticked by default: install={s['install']} launch={s['launch']} gentle={s['gentle']}")
    for _ in range(60):
        if (bs().get('plan') or {}).get('draft'):
            break
        time.sleep(1)
    e.settle(6)
    u = e.ui()['rects']
    modes = sorted(k for k in u if k.startswith('build:mode:'))
    check(modes == ['build:mode:area', 'build:mode:draft', 'build:mode:full'], f'modes shown: {modes}')
    print(e.shot('dialog'))
    e.click('build:mode:draft')
    e.click('build:go', frames=8)
    j = bs().get('job')
    check(j and j['mode'] == 'draft', f'draft started from the dialog: {j and j["mode"]}')
    e.settle(30)
    print(e.shot('draft_running'))
    j, dt = wait_job()
    check(j and j.get('exit') == 0, f'draft finished exit={j and j.get("exit")} in {dt:.0f} s, error={j and j.get("error")}')
    print('draft done:', j.get('done'), j.get('finished'))
    e.settle(6)
    print(e.shot('draft_done'))
    check(os.path.exists(W + '/out/rp_wf_edit.bsp'), 'BSP in the sandbox out dir')

    # area around the camera, opened with F9
    e.call(cmd='camera', pos=[-8176, 12000, 900], ang=[30, 90])
    e.key('F9', frames=8)
    check(bs()['dialog'], 'F9 opens the dialog')
    e.click('build:mode:area')
    e.settle(4)
    e.click('build:go', frames=8)
    j, dt = wait_job()
    check(j and j['mode'] == 'area' and j.get('exit') == 0, f'area finished exit={j and j.get("exit")} in {dt:.0f} s, area={j and j.get("area")}')
    e.settle(6)
    print(e.shot('area_done'))

    # full, cancelled through the job window button
    e.key('F9', frames=8)
    e.click('build:mode:full')
    e.click('build:go', frames=8)
    time.sleep(6)
    e.settle(4)
    for _ in range(20):
        if e.rect('build:cancel'):
            break
        e.settle(10)
    e.click('build:cancel', frames=8)
    j, dt = wait_job(120)
    check(j and j.get('cancelled') and not j.get('running'), f'full build cancelled: cancelled={j and j.get("cancelled")} exit={j and j.get("exit")} after {dt:.0f} s')
    e.settle(6)
    print(e.shot('cancelled'))
    after = os.path.getmtime(game_maps) if os.path.exists(game_maps) else None
    check(before == after, f'game maps folder untouched: {before} == {after}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
