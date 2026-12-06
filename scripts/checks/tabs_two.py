"""Two editor windows on one tab list, by real input, on sandbox copies of the build-tool test map.
The first window keeps the list: A gets unsaved work and B opens as a second tab, A parked. A second window
started on A itself says in words that the tabs are in the other window, shows only its own map, and opening D
over unsaved work asks the usual question; nothing it does touches the list or A's parked copy. The second
window quits cleanly, the first is killed: its lock file is left behind. A third window started on the start
screen takes the lock over and lists the open tabs there, A with its dot; a click on A brings its work back.
usage: tabs_two.py [scale]"""
import hashlib, os, shutil, sys, time
SCALE = sys.argv[1] if len(sys.argv) > 1 else '1.0'
from hlib import *

tag = 'tabs2'
M = {k: f'{W}/maps/{tag}_{k}.vmf' for k in 'abcd'}
TABS = W + '/tabs'
LOCK = TABS + '/tabs.lock'
install_copy()
shutil.rmtree(TABS, ignore_errors=True)
base = open(TESTMAP, encoding='utf-8').read().replace('\r\n', '\n')
for p in M.values():
    open(p, 'w', newline='\r\n', encoding='utf-8').write(base)


def sha(p):
    return hashlib.sha256(open(p, 'rb').read()).hexdigest() if os.path.exists(p) else None


def folder():
    """Every file of the tabs folder but the lock, with its contents."""
    return {n: sha(os.path.join(TABS, n)) for n in sorted(os.listdir(TABS)) if n != 'tabs.lock'} if os.path.isdir(TABS) else {}


def lock_pid():
    try:
        return int(open(LOCK).read().strip())
    except (OSError, ValueError):
        return None


def on_screen(e, path, timeout=180):
    t0 = time.time()
    while time.time() - t0 < timeout:
        ok, s = e.try_call(cmd='status')
        if ok and s.get('loaded') and os.path.normcase(os.path.abspath(s.get('file', ''))) == os.path.normcase(os.path.abspath(path)):
            e.settle(6)
            return s
        time.sleep(0.3)
    raise RuntimeError(f'{path} did not come on screen')


def wait_rect(e, name, secs=20):
    end = time.time() + secs
    while time.time() < end:
        r = e.rect(name)
        if r:
            return r
        time.sleep(0.2)
    return None


def click(e, name):
    r = wait_rect(e, name)
    if not r:
        raise RuntimeError(f'no rect {name}')
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=8)


def start(sub, *args):
    return Ed(sub, {'WF_SCALE': SCALE, 'WF_MAPS_DIR': W + '/maps', 'WF_WINDOW': '1280x800', 'WF_CLIPBOARD_TEXT_FILE': f'{W}/{sub}_clip.txt', 'WF_CLIPBOARD_FILE': W + '/no_picture.png'}, args=args)


one = two = three = None
try:
    # the first window keeps the list
    one = start(tag + '_one', M['a'])
    one.wait_loaded()
    one.settle(20)
    check(lock_pid() == one.proc.pid, f'the first window holds the lock ({lock_pid()} = {one.proc.pid})')
    one.house(op='house', a=[-1000, 700], size='s', rooms=1, turn=0, leaf=False)
    one.settle(6)
    sa = one.call(cmd='status')
    one.call(cmd='app', op='dialog_result', kind='open', path=M['b'])
    on_screen(one, M['b'])
    st = one.call(cmd='tabs', op='state')
    check(len(st['tabs']) == 2 and st['tabs'][0]['unsaved'], f'first window: A parked, B open ({[(t["title"], t["unsaved"]) for t in st["tabs"]]})')
    before = folder()
    check(any(n.endswith('.parked.vmf') for n in before), f'A\'s work is parked ({list(before)})')

    # the second window, on A itself: its own single map, said in words
    a_file = sha(M['a'])
    two = start(tag + '_two', M['a'])
    two.wait_loaded()
    two.settle(20)
    check(lock_pid() == one.proc.pid, f'the lock stays with the first window ({lock_pid()})')
    note = wait_rect(two, 'tab:other_window')
    check(note is not None, 'the second window says the tabs are open in the other window')
    two.shot('second_window')
    st2 = two.call(cmd='tabs', op='state')
    check([t['title'] for t in st2['tabs']] == [f'{tag}_a'], f'the second window shows only its own map ({[t["title"] for t in st2["tabs"]]})')
    s2 = two.call(cmd='status')
    check(not s2.get('unsaved') and s2.get('changed_brushes') == 0, f'the second window opened A as its file, without the first one\'s parked work (unsaved {s2.get("unsaved")}, changed blocks {s2.get("changed_brushes")})')
    two.house(op='house', a=[-1000, 700], size='s', rooms=1, turn=0, leaf=False)
    two.settle(6)
    two.call(cmd='app', op='dialog_result', kind='open', path=M['d'])
    two.settle(10)
    asking = two.call(cmd='app', op='state').get('asking')
    check(bool(asking), f'opening D over unsaved work in the second window asks the usual question ({asking})')
    two.shot('second_asks')
    click(two, 'confirm:discard')
    on_screen(two, M['d'])
    check(sha(M['a']) == a_file, 'A\'s file was not written by «Не сохранять» in the second window')
    st2 = two.call(cmd='tabs', op='state')
    check([t['title'] for t in st2['tabs']] == [f'{tag}_d'], f'the second window now holds only D ({[t["title"] for t in st2["tabs"]]})')
    check(folder() == before, 'the second window left the tab list and the parked copy as they were')
    # a clean quit of the second window
    two.try_call(cmd='quit')
    try:
        two.proc.wait(60)
    except Exception:
        pass
    check(two.proc.poll() is not None, 'the second window quits')
    two.stop()
    two = None
    check(lock_pid() == one.proc.pid and folder() == before, 'the second window quitting changes nothing of the first one\'s tabs')
    # the first window still has both tabs and goes on as before
    st = one.call(cmd='tabs', op='state')
    check(len(st['tabs']) == 2, f'the first window still has its two tabs ({len(st["tabs"])})')

    # the first window dies: its lock is left behind
    pid1 = one.proc.pid
    one.stop()
    one = None
    check(lock_pid() == pid1, 'a killed window leaves its lock behind')

    # a new window, no map: it takes the stale lock and lists the tabs on the start screen
    three = start(tag + '_three', '--start')
    end = time.time() + 120
    while time.time() < end and not three.rect('start:tabs'):
        time.sleep(0.5)
    check(lock_pid() == three.proc.pid, f'the new window takes over the lock of the closed one ({lock_pid()} = {three.proc.pid})')
    r0, r1 = three.rect('start:tab:0'), three.rect('start:tab:1')
    check(r0 is not None and r1 is not None, 'the start screen lists both open tabs before any map is opened')
    st = three.call(cmd='tabs', op='state')
    check([t['unsaved'] for t in st['tabs']] == [True, False], f'A carries the unsaved dot, B not ({[(t["title"], t["unsaved"]) for t in st["tabs"]]})')
    three.shot('start_tabs')
    click(three, 'start:tab:0')
    s = on_screen(three, M['a'])
    check(s['unsaved'] and s['changed_brushes'] == sa['changed_brushes'], f'a click on A on the start screen brings its unsaved work back ({s["changed_brushes"]} blocks, was {sa["changed_brushes"]})')
    three.shot('a_back')
    three.stop()
    three = None
except Exception as ex:
    check(False, f'run broke: {ex!r}')
finally:
    for e in (one, two, three):
        if e:
            try:
                e.shot('end')
            except Exception:
                pass
            e.stop()
print('FAILED:' if FAILS else 'ALL OK', len(FAILS))
sys.exit(1 if FAILS else 0)
