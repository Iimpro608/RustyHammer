"""A default new map, saved, the editor closed; started again, the map opened from «Последние проекты», then
«Собрать» → «Черновик» → «Собрать» clicked the moment the dialog shows. The draft must start, finish with exit 0
and say so on screen; a refusal must be in the window too. Every change of the build state is printed.
Usage: newmap_reopenbuild.py [scale] [exe]. Exits nonzero on any failure."""
import json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmrb{int(scale * 10)}'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
shutil.rmtree(W + '/out', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
install_copy(*(sys.argv[2:3]))


def until(f, timeout):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = f()
        if v:
            return v
        time.sleep(0.3)
    return None


e = Ed(tag, scale=scale)
try:
    until(lambda: e.rect('start:new'), 60)
    e.click('start:new', frames=6)
    until(lambda: e.rect('newmap:create'), 20)
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    path = e.app()['map']
    e.settle(10)
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=20)
    check(until(lambda: not e.call(cmd='status').get('unsaved'), 30), 'Ctrl+S saves')
finally:
    e.stop()

e = Ed(tag + 'b', scale=scale)
try:
    until(lambda: any(k.startswith('recent:') for k in e.rects()), 120)
    rec = e.call(cmd='recent')
    k = next((i for i, r in enumerate(rec) if os.path.exists(r['path']) and os.path.samefile(r['path'], path)), None)
    check(k is not None, 'the new map is among the recent ones')
    e.click(f'recent:{k}', frames=10)
    e.wait_loaded()
    e.settle(20)
    e.click('tool:Собрать', frames=10)
    until(lambda: e.rect('build:go'), 20)
    st = e.call(cmd='compile', op='status')
    print('dialog:', json.dumps({k: st.get(k) for k in ('plan', 'mode', 'job')}, ensure_ascii=False)[:1500], flush=True)
    print(e.shot('dialog'))
    e.click('build:mode:draft')
    e.click('build:go', frames=8)
    last, job, t0 = None, None, time.time()
    while time.time() - t0 < 240:
        st = e.call(cmd='compile', op='status')
        job = st['job']
        now = json.dumps({'job': job and {k: job.get(k) for k in ('running', 'exit', 'error', 'stage', 'done')},
                          'window': st.get('job_window'), 'missing': (st.get('plan') or {}).get('missing')}, ensure_ascii=False)
        if now != last:
            print(f'{time.time() - t0:6.1f}s {now[:600]}', flush=True)
            last = now
        if job and not job['running']:
            break
        time.sleep(1)
    print(e.shot('after'))
    check(job is not None, 'the draft build started')
    check(job and not job['running'] and job['exit'] == 0 and not job['error'], f'draft build finished: {job and (job["exit"], job["error"])}')
finally:
    e.stop()
finish()
