"""How long a tab switch takes: a copy of Widows Field and the small build-tool test map, each with unsaved
work, switched back and forth by Ctrl+Tab. Prints each switch (from the key to the map on screen with its
work laid back) as the editor measured it, and asserts the work survived every switch.
usage: tabs_speed.py <copy of Widows Field .vmf>"""
import os, shutil, sys, time
from hlib import *

WF_SRC = sys.argv[1]
WFM = f'{W}/maps/tabspeed_wf.vmf'
SMALL = f'{W}/maps/tabspeed_small.vmf'
install_copy()
shutil.rmtree(W + '/tabs', ignore_errors=True)
shutil.copy2(WF_SRC, WFM)
shutil.copy2(TESTMAP, SMALL)
ed = Ed('tabspeed', {'WF_MAPS_DIR': W + '/maps', 'WF_WINDOW': '1280x800', 'WF_CLIPBOARD_TEXT_FILE': W + '/tabspeed_clip.txt', 'WF_CLIPBOARD_FILE': W + '/no_picture.png'}, args=(WFM,))


def on_screen(path, timeout=600):
    t0 = time.time()
    while time.time() - t0 < timeout:
        ok, s = ed.try_call(cmd='status')
        if ok and s.get('loaded') and os.path.normcase(os.path.abspath(s.get('file', ''))) == os.path.normcase(os.path.abspath(path)):
            return s, time.time() - t0
        time.sleep(0.1)
    raise RuntimeError(f'{path} did not come on screen')


def ctrl_tab():
    ed.inp({'key_down': 'Control'}, {'key': 'Tab'}, {'key_up': 'Control'}, frames=2)


def edit():
    """Unsaved work: a small house, built the way the build tool does it."""
    ed.call(cmd='camera', pos=[0, 0, 2000], ang=[60, 90])
    ed.settle(4)
    ok, r = ed.try_call(cmd='house', op='house', a=[200, 200], size='s', rooms=1, turn=0, leaf=False)
    return ok


try:
    s, t = on_screen(WFM)
    print(f'   Widows Field opened in {s.get("load_s")} s')
    check(edit(), 'unsaved work in Widows Field')
    wf_changes = ed.call(cmd='status')['changed_brushes']
    ed.call(cmd='app', op='dialog_result', kind='open', path=SMALL)
    on_screen(SMALL)
    check(edit(), 'unsaved work in the small map')
    small_changes = ed.call(cmd='status')['changed_brushes']
    times = {'wf': [], 'small': []}
    for _ in range(3):
        for path, key, n in ((WFM, 'wf', wf_changes), (SMALL, 'small', small_changes)):
            ctrl_tab()
            if key == 'wf' and not times['wf']:
                # over a second: the window has to say it is busy, not look frozen
                t1, mid = time.time(), {}
                while time.time() - t1 < 3 and not mid.get('loading'):
                    mid = ed.call(cmd='tabs', op='state')
                marks = ((ed.ui() or {}).get('rects') or {}) if mid.get('loading') else {}
                ed.shot('switching_to_wf')
                check(mid.get('loading') and 'tab:opening' in marks, f'while Widows Field loads the strip says «Открываю…» ({sorted(k for k in marks if k.startswith("tab"))})')
            s, wall = on_screen(path)
            ed.settle(4)
            sw = ed.call(cmd='tabs', op='state').get('last_switch_s')
            times[key].append(sw)
            print(f'   to {key}: {sw} s by the editor, {wall:.2f} s from the key by the clock; changed blocks {s["changed_brushes"]}')
            check(s['unsaved'] and s['changed_brushes'] == n, f'{key}: its unsaved work is back ({s["changed_brushes"]} of {n})')
    for k, v in times.items():
        v = [x for x in v if x is not None]
        print(f'   switch to {k}: min {min(v):.2f} s, max {max(v):.2f} s' if v else f'   switch to {k}: not measured')
    ed.shot('end_speed')
except Exception as e:
    check(False, f'run broke: {e!r}')
finally:
    ed.stop()
print('FAILED:' if FAILS else 'ALL OK', len(FAILS))
sys.exit(1 if FAILS else 0)
