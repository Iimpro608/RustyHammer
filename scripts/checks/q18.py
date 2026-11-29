"""QA #18: the restore prompt does not offer changes that were undone, or thrown away at exit. Real input:
edit, wait for the autosave, undo, close the window; edit, wait, close, answer «не сохранять»; each next start offers nothing."""
import glob, os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

AUTO = W + '/autosave'


def autos():
    return sorted(glob.glob(AUTO + '/*.autosave.vmf'))


def start(tag):
    e = Ed(tag)
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    return e


def edit_and_wait(e, z):
    p = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]
    pid, o = p['id'], p['origin']
    e.call(cmd='select', ids=[pid])
    e.call(cmd='camera', pos=[o[0] - 190, o[1] - 190, o[2] + 120], ang=[22, 45])
    e.settle(10)
    r = e.rect('axis:Место:2')
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=6)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, *[{'text': c} for c in str(z)], {'key': 'Enter'}, frames=8)
    e.inp({'move': [600, 500]}, frames=3)
    t0 = time.time()
    while time.time() - t0 < 100 and not autos():
        e.settle(30)
    check(bool(autos()), f'autosave written after {time.time() - t0:.0f} s: {autos()}')


def close_and_wait(e, answer=None):
    e.call(cmd='input', steps=['close_window'])
    if answer:
        e.settle(10)
        for _ in range(20):
            if e.rect(answer):
                break
            e.settle(5)
        print(e.shot('asked'))
        e.call(cmd='input', steps=[{'move': [(e.rect(answer)[0] + e.rect(answer)[2]) / 2, (e.rect(answer)[1] + e.rect(answer)[3]) / 2]}, {'wait': 2}, {'click': 'left'}])
    try:
        e.proc.wait(30)
    except Exception:
        pass
    check(e.proc.poll() is not None, f'window closed, editor exited ({e.proc.poll()})')
    e.stop()


for f in glob.glob(AUTO + '/*'):
    os.remove(f)
e = start('q18a')
try:
    e.call(cmd='project', op='set', map={'autosave_min': 1})
    edit_and_wait(e, 900)
    e.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    check(not e.call(cmd='status')['unsaved'], 'undone to the file')
    close_and_wait(e)
except Exception:
    e.stop()
    raise
check(not autos(), f'clean exit leaves no autosave: {autos()}')

e = start('q18b')
try:
    check('restore_offer' not in e.call(cmd='status'), 'no restore offer after the undone edit')
    edit_and_wait(e, 950)
    close_and_wait(e, 'exit:discard')
except Exception:
    e.stop()
    raise
check(not autos() and glob.glob(AUTO + '/*.discarded.vmf'), f'thrown away at exit: autosave kept aside {glob.glob(AUTO + "/*")}')

e = start('q18c')
try:
    st = e.call(cmd='status')
    check('restore_offer' not in st, f'no restore offer after «не сохранять»: {st.get("restore_offer")}')
    print(e.shot('third_start'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
