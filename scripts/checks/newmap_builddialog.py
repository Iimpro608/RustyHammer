"""The build dialog and window of a new map, through input.
1) The build folder cannot be made (WF_OUT_DIR under a file): «Собрать» is clicked, the dialog stays open and says
   «Сборка не началась: …» under the button with what to do; the editor log has the refusal.
2) A good folder: before the first build the dialog gives no guessed time («первая сборка, время уточнится»); the
   draft runs, the log has its start and end, Esc closes «Сборка готова»; the next dialog shows the measured time.
Usage: newmap_builddialog.py [scale]. Exits nonzero on any failure."""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmbd{int(scale * 10)}'
LOG = W + '/lad/RustyHammer/rusty-hammer.log'


def fresh():
    shutil.rmtree(MAPS, ignore_errors=True)
    shutil.rmtree(W + '/lad', ignore_errors=True)
    shutil.rmtree(W + '/out', ignore_errors=True)
    for f in ('settings.json', 'prefs.json'):
        if os.path.exists(f'{W}/{f}'):
            os.remove(f'{W}/{f}')
    open(W + '/settings.json', 'w').write('{"tour_done": true}')
    os.makedirs(W + '/lad/RustyHammer', exist_ok=True)
    open(W + '/lad/RustyHammer/help_seen', 'w').write('1')


def until(f, timeout):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = f()
        if v:
            return v
        time.sleep(0.3)
    return None


def log():
    return open(LOG, encoding='utf-8', errors='replace').read() if os.path.exists(LOG) else ''


def stable(e, name, timeout):
    """The rect once two reads a moment apart agree: the first frames after the start are laid out at scale 1."""
    t0, last = time.time(), None
    while time.time() - t0 < timeout:
        r = e.rect(name)
        if r and r == last:
            return r
        last = r
        time.sleep(0.3)
    return None


def new_map(e):
    before = stable(e, 'start:new', 60)
    e.click('start:new', frames=6)
    if not until(lambda: e.rect('newmap:create'), 20):
        u = e.ui()
        print('no «Новая карта» dialog:', e.shot('no_dialog'), flush=True)
        print('  start:new', before, '->', e.rect('start:new'), 'pointer', u.get('pointer'), 'over_ui', u.get('over_ui'),
              'popup', u.get('popup_open'), 'windows', u.get('windows'), flush=True)
        print('  app', e.app(), flush=True)
        raise RuntimeError('no rect newmap:create')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    e.settle(10)


def dialog(e):
    e.click('tool:Собрать', frames=10)
    p = until(lambda: e.rect('build:go') and (e.call(cmd='compile', op='status').get('plan') or {}).get('draft'), 30)
    if not p:
        raise RuntimeError('no build dialog')
    return e.call(cmd='compile', op='status')['plan']


install_copy()
fresh()
open(W + '/blocker', 'w').write('a file where the build folder would go')
e = Ed(tag, scale=scale, extra_env={'WF_OUT_DIR': W + '/blocker/out'})
try:
    new_map(e)
    plan = dialog(e)
    check(not plan.get('missing'), f'1: nothing missing, «Собрать» is on: {plan.get("missing")}')
    e.click('build:mode:draft')
    e.click('build:go', frames=10)
    ref = until(lambda: e.rect('build:refused'), 15)
    st = e.call(cmd='compile', op='status')
    print(e.shot('refused'))
    go = e.rect('build:go')
    check(ref is not None and go is not None, f'1: the dialog stays open and says why: {ref}')
    check(ref and go and ref[1] >= go[3] - 2 and ref[0] < go[2], f'1: the reason sits under «Собрать»: {ref} / {go}')
    check(st['job'] is None, '1: no build started')
    check('сборка «draft» не начата: В папку сборки' in log() and '«Другая папка…»' in log(), '1: the log has the refusal and it names what to do')
    e.key('Escape', frames=6)
    print(e.shot('esc'))
    check(e.rect('build:go') is None, '1: Esc closes the dialog')
    e.click('tool:Собрать', frames=10)
    until(lambda: e.rect('build:go'), 20)
    check(e.rect('build:refused') is None, '1: a dialog opened again starts without the old reason')
finally:
    e.stop()

fresh()
e = Ed(tag + 'b', scale=scale)
try:
    new_map(e)
    plan = dialog(e)
    check(plan['draft'].get('measured') is False, f'2: before the first build the time is a guess: {plan["draft"]}')
    print(e.shot('first'))
    e.click('build:mode:draft')
    e.click('build:go', frames=10)
    job = until(lambda: (lambda j: j if j and not j['running'] else None)(e.call(cmd='compile', op='status')['job']), 240)
    check(job and job['exit'] == 0 and not job['error'], f'2: the draft is built: {job and (job["exit"], job["error"])}')
    e.wait_rect('job:close')
    print(e.shot('done'))
    check('сборка «draft» начата' in log() and 'сборка «draft» готова' in log(), '2: the log has the start and the end')
    e.key('Escape', frames=8)
    st = e.call(cmd='compile', op='status')
    check(e.rect('job:close') is None and not st.get('job_window'), f'2: Esc closes «Сборка готова»: window {st.get("job_window")}')
    print(e.shot('closed'))
    plan = dialog(e)
    check(plan['draft'].get('measured') is True, f'2: the next dialog has the measured time: {plan["draft"]}')
    print(e.shot('second'))
finally:
    e.stop()
finish()
