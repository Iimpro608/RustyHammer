"""Review #12: an autosave is offered back only against the map it was taken from. One left by a crash is
offered; the same file made against another generation of the map (most things gone by id) is not. Real input."""
import glob, os, re, sys, time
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



for f in glob.glob(AUTO + '/*'):
    os.remove(f)
e = start('q12a')
try:
    edit_and_wait(e, 700)
finally:
    e.stop()          # as a crash: the autosave stays
check(bool(autos()), f'autosave left behind: {autos()}')

e = start('q12b')
try:
    st = e.call(cmd='status')
    print(e.shot('offer'))
    check('restore_offer' in st, f'the crash autosave is offered: {st.get("restore_offer")}')
finally:
    e.stop()

f = autos()[0]
t = open(f, encoding='utf-8', newline='').read()
blocks = list(re.finditer(r'(?ms)^entity\r?\n\{.*?^\}\r?\n', t))
drop = [m for i, m in enumerate(blocks) if i % 2 == 0]
for m in reversed(drop):
    t = t[:m.start()] + t[m.end():]
open(f, 'w', encoding='utf-8', newline='').write(t)
os.utime(f, (time.time(), time.time()))
print(f'autosave rewritten as another map: {len(drop)} of {len(blocks)} entities gone')

e = start('q12c')
try:
    st = e.call(cmd='status')
    print(e.shot('no_offer'))
    check('restore_offer' not in st, f'an autosave of another map generation is not offered: {st.get("restore_offer")}')
    check(os.path.exists(f), 'that file is left on disk')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
