"""Where «Невидимые грани» keeps the old materials, by real input on a sandbox map.

<map>.nodraw.json beside the map is written when the map is saved and lists only faces that are nodraw in the
saved map: nothing appears on «Перекрасить» alone; undo then save leaves no file; save after redo lists every face;
«Сохранить как» puts the list beside the new file; a copy of unsaved work taken back after the editor was killed
still gives the faces back once saved. A map opened without the file simply offers nothing to give back.

usage: python opt_nodraw_file.py"""
import glob, json, os, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

A.W = A.SB + '/sbnodrawfile'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wfnodraw.exe'
for d in ('maps', 'lad', 'autosave', 'edit'):
    shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{A.W}/{f}'):
        os.remove(f'{A.W}/{f}')
os.makedirs(A.SHOTS, exist_ok=True)
os.makedirs(A.W + '/autosave', exist_ok=True)
A.install_copy(A.BUILT)
B = 'BRICK/BRICKWALL001A'


def write(name):
    w = [((-16, -16, -16), (1040, 1040, 0)), ((-16, -16, 256), (1040, 1040, 272)), ((-16, -16, 0), (0, 1040, 256)), ((1024, -16, 0), (1040, 1040, 256)),
         ((0, -16, 0), (1024, 0, 256)), ((0, 1024, 0), (1024, 1040, 256)), ((200, 600, 16), (264, 664, 80)), ((600, 600, 16), (664, 664, 80))]
    world = ''.join(A.box(*lo, *hi, B, 1001 + i) for i, (lo, hi) in enumerate(w))
    text = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
            'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + world + '}\n'
            'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"origin" "200 200 8"\n\t"angles" "0 0 0"\n}\n'
            # world crates standing on detail slabs: the crates' bottoms are hidden and only the search finds them
            'entity\n{\n\t"id" "210"\n\t"classname" "func_detail"\n' + A.box(150, 550, 0, 314, 714, 16, B, 2101) + A.box(550, 550, 0, 714, 714, 16, B, 2102) + '}\n')
    d = f'{A.MAPS}/{name}'
    os.makedirs(d)
    open(f'{d}/{name}.vmf', 'w', encoding='utf-8', newline='\r\n').write(text)
    json.dump({'format': 1, 'name': name, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{d}/{name}.rhproj', 'w'), indent=1)
    return f'{d}/{name}.vmf'


def side_file(vmf):
    return vmf[:-4] + '.nodraw.json'


def records(vmf):
    p = side_file(vmf)
    return len(json.load(open(p, encoding='utf-8'))['faces']) if os.path.exists(p) else None


def hidden(e):
    return e.call(cmd='opt', op='hidden')


def reach(e, name, frames=4):
    for _ in range(60):
        r, side = e.rect(name), e.rect('opt:tools')
        if not side:
            e.click('seg:Оптимизация', frames=6)
            continue
        if r and r[1] >= side[1] + 30 and r[3] <= side[3] - 4:
            break
        down = not r or r[3] > side[3] - 4
        e.inp({'move': [(side[0] + side[2]) / 2, (side[1] + side[3]) / 2]}, {'wheel': -2 if down else 2}, frames=3)
    e.click(name, frames=frames)


def find_and_paint(e):
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    reach(e, 'opt:hidden:scan', frames=6)
    t0 = time.time()
    while time.time() - t0 < 60:
        h = hidden(e)
        if h['scanned'] and not h['busy']:
            break
        time.sleep(0.2)
    n = h['count']
    print('  search:', {k: h[k] for k in ('scanned', 'busy', 'count', 'on', 'note')})
    reach(e, 'opt:hidden:apply', frames=8)
    return n


def save(e):
    e.ctrl('s')
    for _ in range(100):
        if not e.unsaved():
            return True
        time.sleep(0.1)
    return False


vmf = write('room')
e = A.Ed('nd', args=[vmf])
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    n = find_and_paint(e)
    check(n >= 2, f'hidden faces found and repainted: {n}')
    check(hidden(e)['back'] == n, f'«Вернуть как было» counts {hidden(e)["back"]}')
    check(records(vmf) is None, 'after «Перекрасить» alone nothing is written beside the map')
    waiting = glob.glob(A.W + '/lad/**/nodraw/*.json', recursive=True)
    check(len(waiting) == 1, f'the old materials wait in the editor\'s own folder: {waiting}')
    e.ctrl('z')
    check(hidden(e)['back'] == 0, 'Ctrl+Z: nothing to give back')
    save(e)
    check(records(vmf) is None, 'undo, then save: no file beside the map')
    e.ctrl('y')
    check(save(e), 'Ctrl+Y, Ctrl+S saved')
    check(records(vmf) == n, f'save: the file lists every repainted face ({records(vmf)} of {n})')
    check(not glob.glob(A.W + '/lad/**/nodraw/*.json', recursive=True), 'and nothing waits any more')
    e.ctrl('z')
    check(save(e), 'Ctrl+Z, Ctrl+S saved')
    check(records(vmf) is None, f'undo, then save: the stale list is gone ({records(vmf)})')
    e.ctrl('y')
    other = f'{A.MAPS}/room/room_copy.vmf'
    e.call(cmd='save_as', path=other)
    for _ in range(100):
        if not e.unsaved():
            break
        time.sleep(0.1)
    check(records(other) == n, f'«Сохранить как»: the list lies beside the new file ({records(other)})')
    check(hidden(e)['back'] == n, f'and «Вернуть как было» still counts {hidden(e)["back"]}')
    check(True, 'shot ' + e.shot('1_saved_as'))
finally:
    e.stop()

# killed with unsaved repainting, then the copy is taken back
vmf2 = write('room2')
e = A.Ed('nd2', args=[vmf2])
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    n2 = find_and_paint(e)
    t0 = time.time()
    while time.time() - t0 < 20 and not glob.glob(A.W + '/autosave/*.crash.*'):
        time.sleep(0.25)
    time.sleep(1.0)
    check(bool(glob.glob(A.W + '/autosave/*.crash.*')), 'a copy of unsaved work is on disk')
finally:
    e.stop()
check(records(vmf2) is None, 'killed before saving: nothing beside the map')
e = A.Ed('nd3', args=[vmf2])
try:
    e.wait_loaded(timeout=600)
    e.settle(10)
    r = e.wait_rect('restore:yes', timeout=30)
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=10)
    e.key('Escape', frames=6)
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    e.settle(6)
    check(hidden(e)['back'] == n2, f'the work taken back: «Вернуть как было» counts {hidden(e)["back"]} of {n2}')
    check(save(e), 'Ctrl+S saved')
    check(records(vmf2) == n2, f'and the list lies beside the map ({records(vmf2)})')
finally:
    e.stop()

# a map without the file: nothing breaks, nothing is offered
os.remove(side_file(vmf2))
e = A.Ed('nd4', args=[vmf2])
try:
    e.wait_loaded(timeout=600)
    e.key('Escape', frames=6)
    e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
    e.settle(6)
    h = hidden(e)
    check(h['back'] == 0 and e.rect('opt:hidden:restore') is None, f'opened without the file: «Вернуть как было» is not offered ({h["back"]})')
    check(True, 'shot ' + e.shot('2_no_file'))
finally:
    e.stop()
if not A.FAILS:
    shutil.rmtree(A.W + '/maps', ignore_errors=True)
A.finish()
