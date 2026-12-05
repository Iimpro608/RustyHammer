"""Tabs by real input, on sandbox copies of the build-tool test map. Map A gets a house (saved) and a second,
unsaved one; the first house is picked and copied. Map B opens as a second tab with no question: A's unsaved
work is parked, its file untouched. In B the house is pasted at the cursor. A click on A's tab brings A back
with its unsaved house, its undo list, its camera and its pick; Ctrl+S saves A; Ctrl+Tab and Ctrl+Shift+Tab
go round. × on B (not on screen, unsaved) asks; «Отмена» keeps it. The editor is then killed and started
again: both tabs are back, B's unsaved paste comes back when its tab is picked (one undo step, said in a
note). Ctrl+W on B asks, «Не сохранять» closes it and A takes the window. B's file is never written; A
written by Ctrl+S reads back byte for byte. The right-click menu is checked to fit the window at the scale given.
usage: tabs_switch.py [scale] [simple]   (simple: no settings file, as a fresh install, which starts in «Простой»)"""
import hashlib, os, re, shutil, sys, time
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
simple = 'simple' in sys.argv[2:]
tag = 'tabsw_' + scale.replace('.', '') + ('_s' if simple else '')
A = f'{W}/maps/{tag}_a.vmf'
B = f'{W}/maps/{tag}_b.vmf'
CLIP = f'{W}/{tag}_clipboard.txt'
TABS = W + '/tabs'
install_copy()
shutil.rmtree(TABS, ignore_errors=True)
if os.path.exists(CLIP):
    os.remove(CLIP)
if simple and os.path.exists(W + '/settings.json'):
    os.remove(W + '/settings.json')

base = open(TESTMAP, encoding='utf-8').read().replace('\r\n', '\n')
lamp = 'entity\n{\n\t"id" "100001"\n\t"classname" "light"\n\t"targetname" "lampa"\n\t"origin" "1000 1000 96"\n\t"_light" "200 200 255 100"\n}\n'
open(A, 'w', newline='\r\n', encoding='utf-8').write(base)
open(B, 'w', newline='\r\n', encoding='utf-8').write(base.replace('cameras\n{', lamp + 'cameras\n{'))


def sha(p):
    return hashlib.sha256(open(p, 'rb').read()).hexdigest()


def solids_of_parts(p):
    t = open(p, encoding='utf-8').read().replace('\r\n', '\n')
    out = []
    for m in re.finditer(r'^entity\n\{\n(.*?)^\}\n', t, re.M | re.S):
        if '"rh_part"' in m.group(1):
            out += [int(x) for x in re.findall(r'\tsolid\n\t\{\n\t\t"id" "(\d+)"', m.group(1))]
    return out


ed = None


def start(map_path):
    e = Ed(tag, {'WF_SCALE': scale, 'WF_CLIPBOARD_TEXT_FILE': CLIP, 'WF_CLIPBOARD_FILE': W + '/no_picture.png', 'WF_MAPS_DIR': W + '/maps', 'WF_WINDOW': '1280x800'}, args=(map_path,))
    e.wait_loaded()
    time.sleep(2)
    return e


def keys(*mods_and_key, frames=10):
    *mods, k = mods_and_key
    ed.inp(*[{'key_down': m} for m in mods], {'key': k}, *[{'key_up': m} for m in reversed(mods)], frames=frames)


def tabs():
    return ed.call(cmd='tabs', op='state')


def on_screen(path, timeout=180):
    """Waits until `path` is the loaded map, by the editor's state, not by frames."""
    t0 = time.time()
    while time.time() - t0 < timeout:
        ok, s = ed.try_call(cmd='status')
        if ok and s.get('loaded') and os.path.normcase(os.path.abspath(s.get('file', ''))) == os.path.normcase(os.path.abspath(path)):
            ed.settle(6)
            return s
        time.sleep(0.3)
    raise RuntimeError(f'{path} did not come on screen')


def click(name, frames=8):
    r = ed.rect(name)
    if not r:
        raise RuntimeError(f'no rect {name}')
    ed.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=frames)


def cam():
    c = ed.call(cmd='camera')
    return c['pos'], c['ang']


def things_picked():
    return sorted(ed.call(cmd='select', ids=[], add=True)['selection'])


def menu_fits():
    """Right click on the ground, in a part of the view no card covers: the menu opens, and every row of it lies
    inside the window."""
    v = (ed.ui() or {}).get('view_rect') or [0, 0, 1280, 800]
    # view_rect is [left, top, right, bottom] in the same units as the marks the clicks use
    p = [v[0] + 0.2 * (v[2] - v[0]), v[1] + 0.45 * (v[3] - v[1])]
    ed.inp({'move': p}, {'wait': 2}, {'click': 'right'}, frames=10)
    rects = (ed.ui() or {}).get('rects') or {}
    rows = {k: v for k, v in rects.items() if k.startswith('ctx:')}
    sw, sh = 1280 / float(scale), 800 / float(scale)
    out = [k for k, v in rows.items() if v[0] < -1 or v[1] < -1 or v[2] > sw + 1 or v[3] > sh + 1]
    ed.shot('menu')
    ed.inp({'key': 'Escape'}, frames=6)
    return len(rows), out


def near(a, b, d=2.0):
    return all(abs(x - y) <= d for x, y in zip(a, b))


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


try:
    ed = start(A)
    ed.call(cmd='camera', pos=[-800, -2300, 900], ang=[35, 90])
    ed.settle(8)
    ok, h = ed.try_call(cmd='house', op='house', a=[-1000, -900], size='m', rooms=2, turn=0, leaf=True)
    if not ok:
        h = ed.house(op='house', a=[-1000, -900], size='m', rooms=2, turn=0, leaf=False)
    ed.settle(8)
    ed.call(cmd='save')
    a1 = sha(A)
    b0 = sha(B)
    house = solids_of_parts(A)
    check(len(house) > 6, f'map A has a saved house ({len(house)} blocks)')
    # unsaved work in A: a second house
    ed.house(op='house', a=[-1000, 700], size='s', rooms=1, turn=0, leaf=False)
    ed.settle(6)
    ed.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=6)
    ed.call(cmd='brush', op='select', ids=house)
    keys('Control', 'c')
    ed.call(cmd='camera', pos=[-700, -2100, 800], ang=[30, 95])
    ed.settle(6)
    sa = ed.call(cmd='status')
    cam_a = cam()
    # a pick grown from one block (as a click and «]» make it): the block it grew from and how far it reaches
    # must come back too, or «больше / меньше» would start over
    ed.call(cmd='brush', op='select', brush=house[0], structure=True, reach=2)
    info_a = ed.call(cmd='brush', op='info')
    sel_a = sorted(info_a.get('ids') or [])
    reach_a = info_a.get('reach')
    pts_a = things_picked()
    check(sel_a and reach_a is not None and not pts_a, f'A has a grown pick of the house ({len(sel_a)} blocks, reach {reach_a}, things {pts_a})')
    print('   A before:', 'undo', sa['undo'], 'unsaved', sa['unsaved'], 'picked', len(sel_a), 'camera', cam_a)
    check(sa['unsaved'] and sa['undo'] >= 2, 'A has unsaved work and an undo list')
    st = tabs()
    check(len(st['tabs']) == 1 and st['tabs'][0]['active'], f'one tab for the open map: {st}')
    ed.shot('a_one_tab')

    # B as «Открыть» / «+» hands it over (the native dialog itself cannot be driven)
    ed.call(cmd='app', op='dialog_result', kind='open', path=B)
    on_screen(B)
    app = ed.call(cmd='app', op='state')
    check(not app.get('asking'), 'opening B asked nothing: A\'s work waits in its tab')
    st = tabs()
    print('   tabs:', [(t['title'], t['active'], t['unsaved']) for t in st['tabs']], 'switch', st.get('last_switch_s'))
    check(len(st['tabs']) == 2 and st['tabs'][1]['active'] and st['tabs'][0]['unsaved'], 'B is the second tab, A keeps a dot')
    check(sha(A) == a1, 'A\'s file was not written by leaving it')
    check(any(n.endswith('.parked.vmf') for n in os.listdir(TABS)), 'A\'s unsaved work is parked in the data folder')
    ed.shot('b_two_tabs')

    # the house pasted into B at the cursor
    ed.call(cmd='camera', pos=[-800, 0, 1100], ang=[50, 90])
    ed.settle(8)
    p = px((-800, 900, 0))[0]
    ed.inp({'move': p}, {'wait': 6}, frames=6)
    keys('Control', 'v', frames=16)
    sb = ed.call(cmd='status')
    check(sb['unsaved'] and sb['changed_brushes'] >= len(house), f'B got the house ({sb["changed_brushes"]} blocks)')
    ed.shot('b_pasted')

    # back to A by a click on its tab
    click('tab:0')
    s = on_screen(A)
    st = tabs()
    print('   back on A:', 'undo', s['undo'], 'unsaved', s['unsaved'], 'switch', st.get('last_switch_s'), 's')
    check(s['unsaved'] and s['undo'] == sa['undo'], f'A came back unsaved with its undo list ({s["undo"]} steps, was {sa["undo"]})')
    check(s['changed_brushes'] == sa['changed_brushes'] and s['changed_entities'] == sa['changed_entities'], 'A has exactly its unsaved changes again')
    check(near(cam()[0], cam_a[0]) and near(cam()[1], cam_a[1], 0.5), f'A\'s camera is where it was: {cam()} vs {cam_a}')
    info_now = ed.call(cmd='brush', op='info')
    sel_now = sorted(info_now.get('ids') or [])
    check(sel_now == sel_a and info_now.get('reach') == reach_a, f'A\'s pick is back with its reach ({len(sel_now)} blocks, reach {info_now.get("reach")}, was {reach_a})')
    check(things_picked() == pts_a, f'…and no thing added to it ({things_picked()})')
    check(st['tabs'][1]['unsaved'] and not st['tabs'][1]['active'], 'B now waits with a dot')
    check(sha(A) == a1 and sha(B) == b0, 'neither file was written by switching')
    ed.shot('a_back')
    n, off = menu_fits()
    check(n > 0 and not off, f'the right-click menu opens at {scale} and fits the window ({n} rows, outside {off})')
    # one undo step of A still works after the switch: the second house goes, Ctrl+Y brings it back
    keys('Control', 'z')
    check(ed.call(cmd='status')['undo'] == sa['undo'] - 1, 'Ctrl+Z works on A\'s kept list')
    keys('Control', 'y')
    keys('Control', 's', frames=20)
    s = ed.call(cmd='status')
    check(not s['unsaved'] and sha(A) != a1, 'Ctrl+S saved A')
    a2 = sha(A)

    # Ctrl+Tab / Ctrl+Shift+Tab go round
    keys('Control', 'Tab')
    s = on_screen(B)
    check(s['unsaved'] and s['changed_brushes'] == sb['changed_brushes'], 'Ctrl+Tab: B with its paste')
    keys('Control', 'Shift', 'Tab')
    s = on_screen(A)
    check(not s['unsaved'], 'Ctrl+Shift+Tab: A, saved')

    # × on B, which is not on screen and holds unsaved work: a question; «Отмена» keeps the tab
    click('tab_close:1')
    st = tabs()
    check(st.get('asking_close') and st['asking_close'].endswith(os.path.basename(B)), f'closing B asks first: {st.get("asking_close")}')
    ed.shot('ask_close')
    click('tab_confirm:cancel')
    check(len(tabs()['tabs']) == 2 and not tabs().get('asking_close'), '«Отмена» keeps B')

    # killed and started again: the tabs and B's parked work are back
    ed.stop()
    ed = None
    ed = start(A)
    st = tabs()
    print('   after restart:', [(t['title'], t['active'], t['unsaved']) for t in st['tabs']])
    check(len(st['tabs']) == 2 and st['tabs'][1]['unsaved'], 'after a restart both tabs are back, B with its dot')
    click('tab:1')
    s = on_screen(B)
    check(s['unsaved'] and s['changed_brushes'] == sb['changed_brushes'], f'B\'s unsaved paste came back after the restart ({s["changed_brushes"]} blocks)')
    check(s['undo'] == 1, f'…as one undo step ({s["undo"]})')
    ed.shot('b_after_restart')
    check(sha(B) == b0, 'B\'s file was never written')

    # Ctrl+W on B with unsaved work: the usual question; «Не сохранять» closes it and A takes the window
    keys('Control', 'w')
    ed.settle(6)
    check(ed.call(cmd='app', op='state').get('asking'), 'Ctrl+W on unsaved B asks')
    ed.shot('ask_ctrl_w')
    click('confirm:discard')
    on_screen(A)
    st = tabs()
    check(len(st['tabs']) == 1 and st['tabs'][0]['active'], f'B is closed and A took the window: {st}')
    check(sha(B) == b0, 'B\'s file is still as it was')
    check(not any(n.endswith('.parked.vmf') for n in os.listdir(TABS)), 'nothing is left parked')

    # A written by Ctrl+S reads back byte for byte
    back = f'{W}/maps/{tag}_a_again.vmf'
    if os.path.exists(back):
        os.remove(back)
    ed.call(cmd='save', path=back)
    check(sha(back) == a2 and sha(A) == a2, 'A opened again and written out is byte for byte the same')
    ed.stop()
    ed = None
except Exception as e:
    check(False, f'run broke: {e!r}')
finally:
    if ed:
        try:
            ed.shot('end')
        except Exception:
            pass
        ed.stop()
print('FAILED:' if FAILS else 'ALL OK', len(FAILS))
sys.exit(1 if FAILS else 0)
