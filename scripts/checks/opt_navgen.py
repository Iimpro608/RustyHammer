"""«Собрать навигацию» against the current NavGen, and the .nav going into the game with its map. By real input, on
sandbox maps; the game's maps folder is a sandbox folder (WF_INSTALL_DIR). NavGen is a copy made once in the
sandbox: it may be rebuilt in its own folder while this runs.

  room   a closed room with a spawn: F9 «Черновик» + «Положить в игру» → «Собрать навигацию»: areas, one spawn
         reached, game models read (NavGen was given --game), no warnings; the .nav lies beside the build and was put
         next to the map in the game, its header holding that map's size. Then «Полный» into the game: the .nav of
         the draft is not copied (the header size differs), the window says so and that the game still holds the
         old one. Navigation again → it goes into the game. «Полный» into the game once more, map unchanged → the
         .nav goes with it and the window says so.
  bare   the same room without a spawn: the result says «на карте нет точки появления игрока — навигация
         построена по всей карте»; its button takes the spawn tool; a click on the floor places one, Ctrl+S, the
         saved file has it.
  big    a map whose build is a Widows Field copy (10–60 s for NavGen): the window keeps drawing frames while it
         runs, the panel shows the elapsed time and the stage in words; NavGen's warnings come as lines with
         «Показать» (the camera flies there); a second run is stopped with «Остановить»: «Остановлено», and no
         NavGen of this sandbox is left running.

usage: python opt_navgen.py [room|bare|big ...]"""
import json, os, shutil, struct, subprocess, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

parts = [a for a in sys.argv[1:] if a in ('room', 'bare', 'big')] or ['room', 'bare', 'big']
A.W = A.SB + '/sbnavgen'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = os.environ.get('OPT_EXE', A.SB + '/opttarget/release/rusty-hammer.exe')
A.EXE = A.W + '/bin/wfnavgen.exe'
NAVGEN = A.W + '/bin/NavGen.exe'
GAME = A.W + '/game_maps'
WF_BSP = A.SB + '/sbnavwf/Вдовье поле копия/rp_wf_edit.bsp'
for d in ('maps', 'out', 'lad', 'autosave', 'game_maps'):
    shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
os.makedirs(GAME)
A.install_copy(A.BUILT)
check(os.path.isfile(NAVGEN), f'NavGen copy in the sandbox, written {time.ctime(os.path.getmtime(NAVGEN))}')
s = json.load(open(A.W + '/settings.json', encoding='utf-8')) if os.path.exists(A.W + '/settings.json') else {}
s['navgen_exe'] = NAVGEN
json.dump(s, open(A.W + '/settings.json', 'w', encoding='utf-8'))


def nav_size(p):
    b = open(p, 'rb').read(16)
    magic, ver, _, size = struct.unpack('<IIII', b)
    return size if magic == 0xFEEDFACE and ver >= 10 else None


def nav(e, **kw):
    return e.call(cmd='opt', op='nav', **kw)


def reach(e, name, click=True, frames=6):
    """Wheel the «Оптимизация» panel until `name` is in sight, then click it."""
    for _ in range(60):
        r, side = e.rect(name), e.rect('opt:tools')
        if not side:
            if e.rect('seg:Оптимизация'):
                e.click('seg:Оптимизация', frames=6)
            else:
                e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=6)
            continue
        if r and r[1] >= side[1] + 4 and r[3] <= side[3] - 4:
            break
        down = not r or r[3] > side[3] - 4
        e.inp({'move': [(side[0] + side[2]) / 2, (side[1] + side[3]) / 2]}, {'wheel': -3 if down else 3}, frames=3)
    if click:
        e.click(name, frames=frames)


def build(e, mode='draft', install=False):
    e.key('F9', frames=8)
    e.click(f'build:mode:{mode}', frames=4)
    on = bool(e.call(cmd='compile', op='status').get('install'))
    if install != on:
        e.click('build:install', frames=4)
    e.click('build:go', frames=8)
    t0, j = time.time(), {}
    while time.time() - t0 < 900:
        j = e.call(cmd='compile', op='status')['job'] or {}
        if j and not j.get('running', True):
            break
        time.sleep(0.3)
    e.settle(6)
    return j


def run_nav(e, timeout=900, during=None):
    reach(e, 'opt:nav:build')
    t0, n = time.time(), {}
    while time.time() - t0 < timeout:
        n = nav(e)
        if during and n.get('running'):
            during(n)
        if not n.get('running') and n.get('result'):
            break
        time.sleep(0.3)
    return n.get('result') or {}


def open_map(tag, vmf):
    e = A.Ed(tag, args=[vmf], extra_env={'WF_INSTALL_DIR': GAME, 'WF_LAUNCH_DRY': '1'})
    e.wait_loaded(timeout=900)
    e.key('Escape', frames=6)
    return e


def strip_spawn(vmf):
    t = open(vmf, encoding='utf-8').read()
    a = t.index('entity\n{\n\t"id" "100"')
    b = t.index('}\n', a) + 2
    open(vmf, 'w', encoding='utf-8', newline='').write(t[:a] + t[b:])


if 'room' in parts:
    vmf = A.make_map('navroom')
    out = A.W + '/out/navroom'
    e = open_map('ngroom', vmf)
    try:
        j = build(e, install=True)
        check(j.get('exit') == 0 and os.path.isfile(f'{GAME}/navroom.bsp'), f'draft put into the sandbox game: {j.get("exit")} {j.get("error")}')
        check(not (j.get('finished') or {}).get('nav'), f'no .nav yet: nothing said about one ({(j.get("finished") or {}).get("nav")})')
        e.key('Escape', frames=6)
        e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
        r = run_nav(e)
        print('  result:', json.dumps({k: v for k, v in r.items() if k != 'notes'}, ensure_ascii=False))
        print('  notes:', [x['text'][:90] for x in r.get('notes') or []])
        check(r.get('areas', 0) > 0, f'areas {r.get("areas")}, links {r.get("links")}, {r.get("sec", 0):.1f} s')
        check(r.get('spawns') == 1 and r.get('reached') == 1 and not r.get('whole'), f'one spawn found and reached, unreachable places dropped: {r.get("spawns")}/{r.get("reached")} whole={r.get("whole")}')
        check(r.get('models_read') is True, f'the game\'s models were read: {r.get("models_read")}')
        check(not r.get('notes'), f'nothing to act on: {r.get("notes")}')
        log = A.log_text()
        check('--game ' in log and '(не найдена)' not in log.split('--game ')[-1].splitlines()[0], 'NavGen was given the game folder: ' + log.split('--game ')[-1].splitlines()[0])
        check(os.path.normcase(r.get('nav', '')) == os.path.normcase(os.path.abspath(f'{out}/navroom.nav')), f'the .nav beside the build: {r.get("nav")}')
        put = ((r.get('in_game') or {}).get('put') or '')
        gnav = f'{GAME}/navroom.nav'
        check(os.path.normcase(put) == os.path.normcase(os.path.abspath(gnav)) and os.path.isfile(gnav), f'and put next to the map in the game: {r.get("in_game")}')
        check(os.path.isfile(gnav) and nav_size(gnav) == os.path.getsize(f'{GAME}/navroom.bsp'), f'its header holds the game map\'s size: {nav_size(gnav) if os.path.isfile(gnav) else None} = {os.path.getsize(f"{GAME}/navroom.bsp")}')
        reach(e, 'opt:nav:game', click=False)
        e.settle(6)
        check(True, 'shot ' + e.shot('1_room_nav'))
        draft_nav = nav_size(gnav)

        j = build(e, mode='full', install=True)
        f = j.get('finished') or {}
        size_full = os.path.getsize(f'{GAME}/navroom.bsp')
        check(j.get('exit') == 0, f'full build into the game: {j.get("exit")}, map {size_full} bytes, the .nav was for {draft_nav}')
        check(size_full != draft_nav and (f.get('nav') or {}).get('old') is True and (f.get('nav') or {}).get('stale') is True, f'the draft\'s .nav is not copied and the game\'s old one is said: {f.get("nav")}')
        check(nav_size(gnav) == draft_nav, 'the .nav in the game is untouched')
        check(e.rect('job:nav') is not None, 'the build window says it')
        check(True, 'shot ' + e.shot('2_full_old_nav'))
        e.key('Escape', frames=6)
        time.sleep(1.5)
        check(nav(e)['result'].get('outdated') is True, 'the panel knows its navigation is for the earlier build')
        reach(e, 'opt:nav:outdated', click=False)
        e.settle(6)
        check(True, 'shot ' + e.shot('2b_panel_outdated'))
        r = run_nav(e)
        check(os.path.normcase((r.get('in_game') or {}).get('put') or '') == os.path.normcase(os.path.abspath(gnav)) and nav_size(gnav) == size_full, f'navigation again → into the game, for the full map: {r.get("in_game")} {nav_size(gnav)}')

        j = build(e, mode='full', install=True)
        f = j.get('finished') or {}
        same = os.path.getsize(f'{GAME}/navroom.bsp') == size_full
        print(f'  full again: {os.path.getsize(f"{GAME}/navroom.bsp")} bytes (was {size_full})')
        if same:
            check((f.get('nav') or {}).get('put') and nav_size(gnav) == size_full, f'unchanged map into the game again: the .nav goes with it — {f.get("nav")}')
        else:
            check((f.get('nav') or {}).get('old') is True, f'the map came out another size: the .nav is held back — {f.get("nav")}')
        check(e.rect('job:nav') is not None, 'the build window says it')
        check(True, 'shot ' + e.shot('3_full_again'))
        time.sleep(1.5)
        check(nav(e)['result'].get('outdated') is (not same), f'the panel: outdated {nav(e)["result"].get("outdated")}')
        e.key('Escape', frames=6)
    finally:
        e.stop()

if 'bare' in parts:
    vmf = A.make_map('navbare')
    strip_spawn(vmf)
    e = open_map('ngbare', vmf)
    try:
        j = build(e)
        check(j.get('exit') == 0, f'the room without a spawn builds: {j.get("exit")} {j.get("error")}')
        e.key('Escape', frames=6)
        e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
        r = run_nav(e)
        notes = r.get('notes') or []
        print('  notes:', [x['text'] for x in notes])
        check(r.get('areas', 0) > 0 and r.get('spawns') == 0 and r.get('whole') is True, f'built over the whole map: areas {r.get("areas")}, spawns {r.get("spawns")}, whole {r.get("whole")}')
        first = notes[0] if notes else {}
        check(first.get('text', '').startswith('На карте нет точки появления игрока — навигация построена по всей карте') and first.get('act') == 'spawn', f'said plainly, with a step: {first}')
        reach(e, 'opt:nav:note:0', click=False)
        e.settle(6)
        check(True, 'shot ' + e.shot('4_bare_result'))
        reach(e, 'opt:nav:act:0', frames=10)
        ui = e.call(cmd='ui')
        check(ui.get('tool') == 'Thing', f'«Поставить точку появления» takes the spawn tool: {ui.get("tool")}, mode {ui.get("work_mode")}')
        v = ui['view_rect']
        cx, cy = (v[0] + v[2]) / 2, (v[1] + v[3]) / 2
        e.inp({'move': [cx, cy + 40]}, {'wait': 4}, frames=4)
        check(True, 'shot ' + e.shot('5_spawn_tool'))
        e.inp({'click': 'left'}, frames=8)
        e.ctrl('s', frames=12)
        saved = open(vmf, encoding='utf-8').read()
        check('info_player_start' in saved, 'a click on the floor placed a spawn, saved in the file')
    finally:
        e.stop()

if 'big' in parts:
    if not os.path.isfile(WF_BSP):
        check(False, f'no Widows Field build copy at {WF_BSP}')
    else:
        vmf = A.make_map('navbig')
        # the document's spawn stands where one of the build's spawns does, so «Показать» has it to select
        t = open(vmf, encoding='utf-8').read().replace('"origin" "256 256 8"', '"origin" "-1024 -256 20"')
        open(vmf, 'w', encoding='utf-8', newline='').write(t)
        out = A.W + '/out/navbig'
        os.makedirs(out, exist_ok=True)
        shutil.copyfile(WF_BSP, f'{out}/navbig.bsp')
        e = open_map('ngbig', vmf)
        try:
            e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
            seen, slow, shots = [], [0.0], []

            def during(n):
                if n.get('line') and (not seen or seen[-1] != n['line']):
                    seen.append(n['line'])
                t = time.time()
                e.settle(2)
                slow[0] = max(slow[0], time.time() - t)
                if not shots and (n.get('running') or {}).get('sec', 0) >= 3:
                    reach(e, 'opt:nav:stage', click=False)
                    shots.append(e.shot('6_big_running'))
                    check(e.rect('opt:nav:time') is not None and e.rect('opt:nav:stop') is not None, 'elapsed time and «Остановить» on the panel while it runs')
            r = run_nav(e, during=during)
            print('  stages:', seen)
            print('  result:', json.dumps({k: v for k, v in r.items() if k != 'notes'}, ensure_ascii=False))
            for k, x in enumerate(r.get('notes') or []):
                print(f'  note {k}: {x["text"]}  [{x["act"]}]')
            check(r.get('areas', 0) > 0, f'built: {r.get("areas")} areas in {r.get("sec", 0):.0f} s')
            check(any('ищу, где можно ходить' in s for s in seen) and all(not s.startswith(('Node', 'Проверено', 'Сетка')) for s in seen), f'stages in words: {seen}')
            check(slow[0] < 1.0, f'the window kept drawing: two frames took at most {slow[0]:.2f} s')
            check(True, 'shot ' + (shots[0] if shots else 'none'))
            shows = [k for k, x in enumerate(r.get('notes') or []) if isinstance(x.get('act'), dict) and 'show' in x['act']]
            check(bool(shows), f'warnings come with «Показать»: lines {shows}')
            mine = [k for k in shows if r['notes'][k]['act']['show'] == [-1024.0, -256.0, 20.0]]
            check(bool(mine), 'the spawn of the document is one of them')
            if mine:
                k = mine[0]
                before = e.call(cmd='status')['camera']
                reach(e, f'opt:nav:act:{k}', frames=12)
                after = e.call(cmd='status')['camera']
                p = r['notes'][k]['act']['show']
                print('  camera', before.get('pos'), '→', after.get('pos'), 'target', p)
                moved = after.get('pos') != before.get('pos')
                close = after.get('pos') and abs(after['pos'][0] - p[0]) < 1500 and abs(after['pos'][1] - p[1]) < 1500
                check(moved and close, '«Показать» flies the camera to that place')
                sel = e.call(cmd='list', selected=True)['entities']
                check([x['class'] for x in sel] == ['info_player_start'], f'and selects the spawn standing there: {sel}')
                reach(e, f'opt:nav:note:{k}', click=False)
                e.settle(8)
                check(True, 'shot ' + e.shot('7_big_show'))
            # stopped mid-way
            reach(e, 'opt:nav:build')
            t0 = time.time()
            while time.time() - t0 < 60 and (nav(e).get('running') or {}).get('sec', 0) < 2:
                time.sleep(0.3)
            reach(e, 'opt:nav:stop', frames=8)
            t0 = time.time()
            while time.time() - t0 < 30 and nav(e).get('running'):
                time.sleep(0.3)
            n = nav(e)
            check('Остановлено' in ((n.get('result') or {}).get('error') or ''), f'«Остановить»: {n.get("result")}')
            ps = subprocess.run(['powershell', '-NoProfile', '-Command', "Get-Process NavGen -ErrorAction SilentlyContinue | ForEach-Object { $_.Path }"], capture_output=True, text=True).stdout
            left = [p for p in ps.splitlines() if os.path.normcase(A.W.replace('/', '\\')) in os.path.normcase(p)]
            check(not left, f'no NavGen of this sandbox left running: {left}')
            reach(e, 'opt:nav:error', click=False)
            e.settle(6)
            check(True, 'shot ' + e.shot('8_big_stopped'))
        finally:
            e.stop()
        if not A.FAILS:
            os.remove(f'{out}/navbig.bsp')

if not A.FAILS:
    shutil.rmtree(A.W + '/maps', ignore_errors=True)
    shutil.rmtree(GAME, ignore_errors=True)
A.finish()
