"""Review #11: no save while a build of the working copy runs (it would race the build on the file and the owner
edits); after the build, the edit still waits and saves. Real input: F9 → full → «Собрать», edit, Ctrl+S, cancel."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'cx11')


def job():
    return e.call(cmd='compile', op='status').get('job') or {}


def ctrl_s():
    e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    e.settle(20)


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    vmf = W + '/edit/rp_widowsfield_a1.vmf'
    e.key('F9', frames=8)
    for _ in range(30):
        if e.rect('build:mode:full'):
            break
        e.settle(5)
    e.click('build:mode:full')
    e.click('build:go', frames=8)
    check(job().get('running'), f'full build running: {job().get("mode")}')

    p = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]
    pid, o = p['id'], p['origin']
    e.call(cmd='select', ids=[pid])
    e.call(cmd='camera', pos=[o[0] - 190, o[1] - 190, o[2] + 120], ang=[22, 45])
    e.settle(10)
    r = e.rect('axis:Место:2')
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=6)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, *[{'text': c} for c in str(round(o[2] + 16))], {'key': 'Enter'}, frames=8)
    mt = os.path.getmtime(vmf)
    ctrl_s()
    print(e.shot('save_during_build'))
    st = e.call(cmd='status')
    check(job().get('running') and st.get('unsaved') and os.path.getmtime(vmf) == mt,
          f'Ctrl+S during the build: file untouched, still unsaved (running={job().get("running")}, unsaved={st.get("unsaved")})')

    for _ in range(20):
        if e.rect('build:cancel'):
            break
        e.settle(10)
    e.click('build:cancel', frames=8)
    t0 = time.time()
    while job().get('running') and time.time() - t0 < 120:
        time.sleep(1)
    check(not job().get('running'), 'build cancelled')
    ctrl_s()
    for _ in range(60):
        st = e.call(cmd='status')
        if not st.get('unsaved') and not st.get('job'):
            break
        e.settle(10)
    check(not st.get('unsaved') and os.path.getmtime(vmf) > mt, f'after the build Ctrl+S saves: unsaved={st.get("unsaved")}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
