"""«Настройки сборки» of a new map through input: with the game folder and vbsp pointing nowhere, «Собрать» shows the
reasons in Russian and «Настройки сборки…»; the window has a red line and «Найти…» for each; once they are set
(the native dialog's answer stands in through `project pick_result`) the window says all is there and the draft
builds. «Файл → Настройки сборки…» opens the same window. Usage: newmap_settings.py [scale]"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmset{int(scale * 10)}'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
install_copy()
e = Ed(tag, scale=scale)
try:
    e.settle(5)
    e.call(cmd='new_map', name='настройки', dir=MAPS, force=True)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 8 and e.ui().get('tour') is None:
        e.settle(3)
    if e.ui().get('tour') is not None:
        e.key('Escape', frames=6)
    good = e.call(cmd='build_settings')
    check(good['ok'], f'fresh project has everything: {good.get("missing")}')
    real_game = os.path.dirname(good['game'])
    real_vbsp = good['tools']['vbsp']
    # setup: a game folder and a vbsp that are not there
    e.call(cmd='project', op='set', game=W + '/nogame', tools={'vbsp': W + '/nowhere/vbsp.exe'})
    s = e.call(cmd='build_settings')
    keys = sorted(m['key'] for m in s['missing'])
    # without tools++ beside the editor vvis and vrad come from the game's bin, so they go with the game folder
    from_game = '++' not in good['tools']['vvis']
    want = ['game', 'vbsp'] + (['vrad', 'vvis'] if from_game else [])
    check(keys == want, f'missing: {keys} (compilers from the game: {from_game})')

    e.click('tool:Собрать', frames=10)
    e.wait_rect('build:go')
    plan = e.call(cmd='compile', op='status')['plan']
    check(plan and len(plan.get('missing') or []) == len(want), f'the build dialog names each: {plan and plan.get("missing")}')
    check(e.rect('build:settings') is not None, 'the build dialog has «Настройки сборки…»')
    print(e.shot('dialog_missing'))
    e.click('build:settings', frames=8)
    e.wait_rect('buildset:game')
    check(e.call(cmd='build_settings')['open'], 'the window is open')
    check(all(e.rect(f'buildset:{k}') for k in ('game', 'vbsp', 'vvis', 'vrad', 'add_folder', 'add_mountcfg', 'output')), '«Найти…» on every line')
    print(e.shot('window_missing'))
    # «Найти…» opens a native dialog on the desktop: not pressed here. Its answer comes through the same command
    e.call(cmd='project', op='pick_result', what='game', path=real_game)
    e.call(cmd='project', op='pick_result', what='tool:vbsp', path=real_vbsp)
    e.settle(6)
    s = e.call(cmd='build_settings')
    check(s['ok'], f'all there after «Найти…»: {s.get("missing")}')
    print(e.shot('window_ok'))
    e.key('Escape', frames=4)
    e.call(cmd='build_settings', show=False)
    e.settle(4)

    e.click('menu:Файл', frames=6)
    e.click('file:buildset', frames=8)
    check(e.call(cmd='build_settings')['open'], '«Файл → Настройки сборки…» opens it')
    e.call(cmd='build_settings', show=False)
    e.settle(4)

    e.call(cmd='compile', op='dialog')
    e.settle(6)
    e.wait_rect('build:go')
    check(e.rect('build:settings') is None, 'nothing missing in the build dialog now')
    e.click('build:go', frames=8)
    t0 = time.time()
    while time.time() - t0 < 300:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(1)
    check(job['exit'] == 0 and not job['error'], f'draft built: {job["exit"]} {job["error"]}')
    print(e.shot('built'))
finally:
    e.stop()
finish()
