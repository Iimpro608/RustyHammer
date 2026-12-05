"""«Собрать навигацию» in «Собрать карту», by real input on a sandbox room built with the game's own compilers
(WF_TOOLSPP=none); the game's maps folder is a sandbox folder (WF_INSTALL_DIR). NavGen is a copy made in the sandbox.

  off      the box is there and unticked; a draft into the game makes no .nav, beside the map or in the game
  on       ticked: a draft into the game, then «Полная»: the build window shows the step «Навигация» and its
           result; the .nav lies beside the .bsp and in the game's maps, both the same bytes, header FEEDFACE v16
           holding that map's size, areas > 0, every area on the room's floor (z 0, inside the walls), the spawn
           standing on one
  area     «Область» greys the box with its reason; a build of areas sent with nav says it was not made
  again    the editor opened again: the box is still ticked
  missing  NavGen set to a path where it is not: the box is greyed with the reason and where to set it; a click
           does not tick it; a draft makes no .nav
  big      a copy of a real map (gm_bigcity from the workshop checks: streets, buildings, roofs, ladders) drafted
           into the game with navigation: many areas on floors of several heights, every ladder joined to areas at
           its top and bottom, the time said; then built again and «Остановить» pressed while NavGen works (a new
           build is refused meanwhile): the
           map stays whole and in the game, the .nav from before is untouched and no half-written file is left

--bundled puts NavGen as the release archive does, NavGen\\NavGen.exe beside the editor, with no path in the
settings, and takes dotnet off PATH: NAVGEN_DIR is then the self-contained folder (scripts/navgen_publish.ps1).
The editor checked is NAV_EXE; it must be newer than every file of src/.

Every window state is audited for cut and overlapping text; with --lang en also for Russian left on screen.

usage: python build_nav.py [--scale 1.0] [--layout simple|full] [--lang ru|en] [--bundled] [off on area again missing big]"""
import argparse, glob, json, os, re, shutil, struct, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

ap = argparse.ArgumentParser()
ap.add_argument('--scale', type=float, default=1.0)
ap.add_argument('--layout', choices=('simple', 'full'), default='simple')
ap.add_argument('--lang', choices=('ru', 'en'), default='ru')
ap.add_argument('--bundled', action='store_true')
ap.add_argument('parts', nargs='*')
args = ap.parse_args()
parts = args.parts or ['off', 'on', 'area', 'again', 'missing']
TAG = f'bn{args.layout[0]}{args.scale:g}{args.lang}{"b" if args.bundled else ""}'.replace('.', '')

REPO = os.path.dirname(os.path.dirname(HERE))
A.W = A.SB + '/sbbuildnav'
A.SHOTS, A.MAPS = A.W + '/shots', A.W + '/maps'
A.BUILT = os.environ.get('NAV_EXE') or sys.exit('NAV_EXE: the editor build to check')
newest = max(glob.glob(REPO + '/src/**/*.rs', recursive=True), key=os.path.getmtime)
if os.path.getmtime(A.BUILT) < os.path.getmtime(newest):
    sys.exit(f'{A.BUILT} is older than {newest}: build it first')
A.EXE = A.W + '/bin/wfbuildnav.exe'
NAVGEN_SRC = os.environ.get('NAVGEN_DIR', 'C:/Users/user/Desktop/gmod-server/AAA_docs/navgen_ext/bin')
NAVGEN = (os.path.dirname(A.EXE) + '/NavGen' if args.bundled else A.W + '/navgen') + '/NavGen.exe'
GAME = A.W + '/game_maps'
NAME = 'navbuild'
# assetslib sets WF_OUT_DIR: the plain build writes to <it>/<map>
OUT = f'{A.W}/out/{NAME}'
for d in ('maps', 'out', 'lad', 'autosave', 'game_maps', 'navgen', 'bin/NavGen'):
    shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
os.makedirs(GAME)
A.install_copy(A.BUILT)
if args.bundled:
    shutil.copytree(NAVGEN_SRC, os.path.dirname(NAVGEN))
    # the archive's users have no .NET: neither does this editor
    os.environ['PATH'] = os.pathsep.join(p for p in os.environ['PATH'].split(os.pathsep) if not os.path.isfile(os.path.join(p, 'dotnet.exe')))
    for k in ('DOTNET_ROOT', 'DOTNET_ROOT_X64', 'DOTNET_ROOT(x86)'):
        os.environ.pop(k, None)
    print('  bundled NavGen', NAVGEN, f'{sum(os.path.getsize(f) for f in glob.glob(os.path.dirname(NAVGEN) + "/**", recursive=True) if os.path.isfile(f)) / 2**20:.1f} MB; dotnet on PATH: {shutil.which("dotnet")}')
else:
    os.makedirs(os.path.dirname(NAVGEN))
    for f in os.listdir(NAVGEN_SRC):
        if f.startswith('NavGen.') and not f.endswith('.pdb'):
            shutil.copy2(f'{NAVGEN_SRC}/{f}', os.path.dirname(NAVGEN))
CYR = re.compile('[\u0400-\u04FF]')


def settings(**kw):
    p = A.W + '/settings.json'
    s = json.load(open(p, encoding='utf-8')) if os.path.exists(p) else {}
    s.update(kw)
    json.dump(s, open(p, 'w', encoding='utf-8'))
    return s


def saved():
    return json.load(open(A.W + '/settings.json', encoding='utf-8'))


def read_nav(path):
    """Areas of a Source .nav (v16) with their corners; the header fields. A count is read before it is added:\n    `off[0] += rd(..)` would take off[0] before rd moved it."""
    raw = open(path, 'rb').read()
    off = [0]

    def rd(fmt):
        v = struct.unpack_from('<' + fmt, raw, off[0])
        off[0] += struct.calcsize('<' + fmt)
        return v if len(v) > 1 else v[0]

    magic, ver, sub, bsp = rd('4I')
    head = {'magic': magic, 'version': ver, 'bsp': bsp, 'bytes': len(raw)}
    if magic != 0xFEEDFACE or ver != 16:
        return head, []
    rd('B')
    for _ in range(rd('H')):
        n = rd('H')
        off[0] += n
    rd('B')
    areas = []
    for _ in range(rd('I')):
        ident, _attr = rd('2I')
        nw, se = rd('3f'), rd('3f')
        ne, sw = rd('2f')
        links = 0
        for _d in range(4):
            k = rd('I')
            links += k
            off[0] += 4 * k
        n = rd('B')
        off[0] += 17 * n
        for _ in range(rd('I')):
            off[0] += 10
            n = rd('B')
            off[0] += 5 * n
        rd('H')
        ladders = []
        for _d in range(2):
            ladders += [rd('I') for _ in range(rd('I'))]
        off[0] += 24
        n = rd('I')
        off[0] += 5 * n
        off[0] += 4
        areas.append({'id': ident, 'nw': nw, 'se': se, 'ne': ne, 'sw': sw, 'links': links, 'ladders': ladders})
    head['ladders'] = []
    for _ in range(rd('I')):
        ident, _width = rd('If')
        top, bottom = rd('3f'), rd('3f')
        _len, _dir = rd('fI')
        tops, low = rd('4I'), rd('I')
        head['ladders'].append({'id': ident, 'top': top, 'bottom': bottom, 'tops': [t for t in tops if t], 'bottom_area': low})
    head['whole'] = off[0] == len(raw)
    return head, areas


def nav_holds(where, nav, bsp):
    """The .nav is a real one for this map: header, size, areas on the floor of the room."""
    check(os.path.isfile(nav) and os.path.getsize(nav) > 16, f'{where}: .nav beside the map, {os.path.getsize(nav) if os.path.isfile(nav) else 0} bytes')
    if not os.path.isfile(nav):
        return []
    head, areas = read_nav(nav)
    check(head['magic'] == 0xFEEDFACE and head['version'] == 16, f'{where}: header FEEDFACE v16: {hex(head["magic"])} v{head["version"]}')
    check(head['bsp'] == os.path.getsize(bsp), f'{where}: header holds the map size {head["bsp"]} = {os.path.getsize(bsp)}')
    check(len(areas) > 0, f'{where}: {len(areas)} areas')
    zs = [z for a in areas for z in (a['nw'][2], a['se'][2], a['ne'], a['sw'])]
    xy = [v for a in areas for v in (a['nw'][0], a['nw'][1], a['se'][0], a['se'][1])]
    check(bool(zs) and all(abs(z) <= 1.0 for z in zs), f'{where}: every area on the floor (z {min(zs, default=None)}..{max(zs, default=None)})')
    check(bool(xy) and all(-1 <= v <= 513 for v in xy), f'{where}: every area inside the walls (x/y {min(xy, default=None)}..{max(xy, default=None)})')
    covered = sum((a['se'][0] - a['nw'][0]) * (a['se'][1] - a['nw'][1]) for a in areas)
    on = [a['id'] for a in areas if a['nw'][0] <= 256 <= a['se'][0] and a['nw'][1] <= 256 <= a['se'][1]]
    check(bool(on) and covered > 0.5 * 512 * 512, f'{where}: the spawn stands on area {on}; areas cover {covered / (512 * 512) * 100:.0f} % of the floor')
    return areas


def status(e):
    return e.call(cmd='compile', op='status')


def fit(e, where, besides=None):
    """Cut or overlapping text on screen now; in English, Russian left. `besides` matches text outside this
    feature: said, not counted."""
    e.settle(4)
    time.sleep(0.15)
    t = e.call(cmd='ui').get('texts') or {}
    cut, over = t.get('cut') or [], t.get('overlap') or []
    if besides:
        other = [c['text'] for c in cut if re.search(besides, c['text'])] + [(o['a'], o['b']) for o in over if re.search(besides, o['a']) or re.search(besides, o['b'])]
        if other:
            print(f'  NOTE {where}: text outside the build window cut or overlapping: {other[:6]}')
        cut = [c for c in cut if not re.search(besides, c['text'])]
        over = [o for o in over if not (re.search(besides, o['a']) or re.search(besides, o['b']))]
    check(not cut and not over, f'{where}: no cut or overlapping text {[c["text"] for c in cut][:4]} {[(o["a"], o["b"]) for o in over][:4]}')
    if args.lang == 'en':
        left = sorted({s for s in t.get('lines') or [] if CYR.search(s)})
        check('lines' in t and not left, f'{where}: no Russian left on screen {left[:6]}')


def reach(e, name):
    """The dialog's middle scrolls: wheel it until `name` is above «Собрать»."""
    for _ in range(40):
        r, go = e.rect(name), e.rect('build:go')
        if not r or not go:
            e.settle(4)
            continue
        if r[3] <= go[1] - 6 and r[1] >= 30:
            return r
        e.inp({'move': [(r[0] + r[2]) / 2, max(60, go[1] - 80)]}, {'wheel': -2 if r[3] > go[1] - 6 else 2}, frames=4)
    return e.rect(name)


def press(e, name, frames=6):
    r = reach(e, name)
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames)


def open_dialog(e):
    tiles = [k for k in e.rects() if k.startswith('tile') and 'Собрать' in k]
    e.click(tiles[0], frames=8) if tiles else e.key('F9', frames=8)
    e.wait_rect('build:go')
    t0 = time.time()
    while time.time() - t0 < 30 and not (status(e).get('plan') or {}).get('plain'):
        time.sleep(0.2)
    e.settle(6)


def build(e, mode, install, nav):
    open_dialog(e)
    e.click(f'build:mode:{mode}', frames=4)
    for _ in range(3):
        if bool(status(e).get('install')) != install:
            press(e, 'build:install', 6)
        s = status(e)
        if s.get('nav_off') is None and bool(s.get('nav')) != nav:
            press(e, 'build:nav', 6)
        s = status(e)
        if bool(s.get('install')) == install and (bool(s.get('nav')) == nav or s.get('nav_off')):
            break
        e.settle(8)
    s = status(e)
    check(bool(s.get('install')) == install and (bool(s.get('nav')) == nav or s.get('nav_off')), f'{mode}: ticked install={s.get("install")} nav={s.get("nav")} off={s.get("nav_off")}')
    e.click('build:go', frames=8)
    t0, j = time.time(), {}
    while time.time() - t0 < 900:
        j = status(e).get('job') or {}
        n = j.get('nav') or {}
        if j and not j.get('running', True) and n.get('state') not in ('waiting', 'running'):
            break
        time.sleep(0.4)
    e.settle(8)
    return j


def open_ed(tag, vmf=None):
    env = {'WF_INSTALL_DIR': GAME, 'WF_LAUNCH_DRY': '1', 'WF_TOOLSPP': 'none'}
    if args.lang == 'en':
        env['WF_LANG'] = 'en'
    e = A.Ed(tag, args=[vmf or VMF], extra_env=env, scale=args.scale, size='1280x800')
    e.wait_loaded(timeout=900)
    e.key('Escape', frames=6)
    if args.lang == 'en':
        e.call(cmd='ui', lines=True)
    return e


NAVGEN_SET = '' if args.bundled else NAVGEN
settings(navgen_exe=NAVGEN_SET, build_nav=False, simple=args.layout == 'simple', lesson_offers=False)
VMF = A.make_map(NAME)
bsp, nav, gbsp, gnav = f'{OUT}/{NAME}.bsp', f'{OUT}/{NAME}.nav', f'{GAME}/{NAME}.bsp', f'{GAME}/{NAME}.nav'

if {'off', 'on', 'area'} & set(parts):
    e = open_ed(TAG)
    try:
        check(e.call(cmd='settings').get('simple', None) in (args.layout == 'simple', None), f'layout {args.layout}')
        if 'off' in parts:
            open_dialog(e)
            s = status(e)
            r = reach(e, 'build:nav')
            check(r is not None and s.get('nav') is False and s.get('nav_off') is None, f'the box is on the dialog, unticked, NavGen found: {r} nav={s.get("nav")} off={s.get("nav_off")}')
            fit(e, 'dialog, box off')
            e.shot('1_dialog_off')
            e.key('Escape', frames=6)
            j = build(e, 'draft', True, False)
            check(j.get('exit') == 0 and os.path.isfile(gbsp), f'draft into the sandbox game: exit {j.get("exit")} {j.get("error")}')
            check(j.get('nav') is None and e.rect('job:nav:step') is None, f'no navigation step: {j.get("nav")}')
            check(not os.path.exists(nav) and not os.path.exists(gnav), f'no .nav beside the map or in the game: {os.listdir(OUT) if os.path.isdir(OUT) else None} {os.listdir(GAME)}')
            e.key('Escape', frames=6)
        if 'on' in parts:
            open_dialog(e)
            press(e, 'build:nav')
            s = status(e)
            check(s.get('nav') is True and e.rect('build:nav:about') is not None, f'a click ticks it and says what it does: nav={s.get("nav")}')
            time.sleep(0.5)
            check(saved().get('build_nav') is True, f'the choice is written into the settings: {saved().get("build_nav")}')
            reach(e, 'build:nav:about')
            fit(e, 'dialog, box on')
            e.shot('2_dialog_on')
            e.key('Escape', frames=6)
            for mode in ('draft', 'full'):
                seen = []
                j = build(e, mode, True, True)
                n = j.get('nav') or {}
                print(f'  {mode}: nav', json.dumps(n, ensure_ascii=False))
                check(j.get('exit') == 0, f'{mode}: the map built with the game\'s compilers: {j.get("exit")} {j.get("error")}')
                tools = ' '.join(j.get('last_lines') or []) + ' ' + A.log_text()
                check('vbsp++' not in tools, f'{mode}: no tools++ in the build')
                check(n.get('state') == 'done' and n.get('areas', 0) > 0, f'{mode}: step «Навигация» done: {n.get("state")} {n.get("areas")} areas, {n.get("sec")} s {n.get("error") or ""}')
                check(os.path.normcase(os.path.abspath(n.get('nav') or '')) == os.path.normcase(os.path.abspath(nav)), f'{mode}: the .nav beside the .bsp: {n.get("nav")}')
                nav_holds(mode, nav, bsp)
                put = (n.get('in_game') or {}).get('put') or ''
                check(os.path.normcase(os.path.abspath(put)) == os.path.normcase(os.path.abspath(gnav)) and os.path.isfile(gnav), f'{mode}: put into the sandbox game next to the map: {n.get("in_game")}')
                check(os.path.isfile(gnav) and open(gnav, 'rb').read() == open(nav, 'rb').read() and read_nav(gnav)[0]['bsp'] == os.path.getsize(gbsp), f'{mode}: the game\'s .nav is the same file, for the game\'s map')
                check(all(e.rect(k) for k in ('job:nav:step', 'job:nav:result', 'job:nav:game')), f'{mode}: the build window shows the step, its result and the game line')
                fit(e, f'build window, {mode} with navigation')
                e.shot(f'3_job_{mode}')
                e.key('Escape', frames=6)
        if 'area' in parts:
            open_dialog(e)
            e.click('build:mode:area', frames=6)
            r = reach(e, 'build:nav:off')
            s = status(e)
            check(r is not None and s.get('nav') is True, f'«Область»: the box greyed with its reason, the choice kept: {r} nav={s.get("nav")}')
            fit(e, 'dialog, area')
            e.shot('4_dialog_area')
            before = status(e).get('nav')
            press(e, 'build:nav', 6)
            check(status(e).get('nav') == before, 'a click on the greyed box changes nothing')
            e.click('build:mode:draft', frames=4)
            e.key('Escape', frames=6)
            # build areas switched on make any build an area build: a start asking for navigation says it is not made
            ok, r = e.try_call(cmd='compile', op='start', mode='area', nav=True, install=False)
            t0, j = time.time(), {}
            while ok and time.time() - t0 < 600:
                j = status(e).get('job') or {}
                if j and not j.get('running', True):
                    break
                time.sleep(0.4)
            e.settle(6)
            n = j.get('nav') or {}
            check(ok and n.get('state') == 'skipped' and 'Област' in n.get('why', ''), f'an area build sent with navigation: {n}')
            check(not os.path.exists(nav) or os.path.getmtime(nav) < os.path.getmtime(bsp), 'no new .nav for the area build')
            check(e.rect('job:nav:skipped') is not None, 'the build window says why')
            fit(e, 'build window, area')
            e.shot('5_job_area')
            e.key('Escape', frames=6)
    finally:
        e.stop()

if 'again' in parts:
    e = open_ed(TAG + 'b')
    try:
        open_dialog(e)
        reach(e, 'build:nav')
        s = status(e)
        check(s.get('nav') is True, f'opened again: the box is still ticked ({s.get("nav")})')
        e.shot('6_dialog_again')
    finally:
        e.stop()

if 'missing' in parts:
    for p in (nav, gnav):
        if os.path.exists(p):
            os.remove(p)
    settings(navgen_exe=A.W + '/nowhere/NavGen.exe', build_nav=True)
    e = open_ed(TAG + 'c')
    try:
        open_dialog(e)
        r = reach(e, 'build:nav:off')
        s = status(e)
        off = s.get('nav_off') or ''
        check(r is not None and 'nowhere' in off, f'no NavGen: the box greyed with the reason: {off}')
        check(('Программа NavGen' in off or 'NavGen program' in off), 'and where to set it')
        fit(e, 'dialog, no NavGen')
        e.shot('7_dialog_missing')
        press(e, 'build:nav', 6)
        e.key('Escape', frames=6)
        j = build(e, 'draft', True, False)
        check(j.get('exit') == 0 and j.get('nav') is None, f'a draft still builds, without navigation: exit {j.get("exit")} nav {j.get("nav")}')
        check(not os.path.exists(nav) and not os.path.exists(gnav), 'no .nav made')
        e.key('Escape', frames=6)
    finally:
        e.stop()

# the list of the map's decals beside the view, not part of the build window
OTHER = r'^(Наклейка|Decal)|^\d+$'
BIG_SRC = A.SB + '/sbws/vmf/gm_bigcity.vmf'
if 'big' in parts:
    big = 'gm_bigcity'
    d = f'{A.MAPS}/{big}'
    os.makedirs(d, exist_ok=True)
    shutil.copy2(BIG_SRC, f'{d}/{big}.vmf')
    json.dump({'format': 1, 'name': big, 'game_content': True, 'mounts': [], 'output': 'out'}, open(f'{d}/{big}.rhproj', 'w'), indent=1)
    src = open(BIG_SRC, encoding='utf-8', errors='replace').read()
    asked_ladders = len(re.findall(r'(?i)"func_useableladder"|"func_ladder"|toolsinvisibleladder', src))
    bbsp, bnav, bgbsp, bgnav = f'{A.W}/out/{big}/{big}.bsp', f'{A.W}/out/{big}/{big}.nav', f'{GAME}/{big}.bsp', f'{GAME}/{big}.nav'
    settings(navgen_exe=NAVGEN_SET, build_nav=True)
    e = open_ed(TAG + 'd', f'{d}/{big}.vmf')
    try:
        j = build(e, 'draft', True, True)
        n = j.get('nav') or {}
        print('  big: nav', json.dumps({k: v for k, v in n.items() if k != 'notes'}, ensure_ascii=False))
        check(j.get('exit') == 0 and os.path.isfile(bgbsp), f'big: {big} built with the game\'s compilers into the sandbox game: exit {j.get("exit")} {j.get("error")}')
        check(n.get('state') == 'done', f'big: step «Навигация» done: {n.get("state")} {n.get("error") or ""}')
        check(isinstance(n.get('sec'), (int, float)) and n['sec'] > 0, f'big: the time is said: {n.get("sec")} s')
        head, areas = read_nav(bnav) if os.path.isfile(bnav) else ({}, [])
        check(head.get('magic') == 0xFEEDFACE and head.get('version') == 16 and head.get('whole') and head.get('bsp') == os.path.getsize(bbsp), f'big: header FEEDFACE v16 for this map, read to its end: {head.get("bsp")} / {os.path.getsize(bbsp) if os.path.isfile(bbsp) else None}')
        check(len(areas) >= 500 and len(areas) == n.get('areas'), f'big: many areas: {len(areas)} (step says {n.get("areas")})')
        bands = {}
        for a in areas:
            z = (a['nw'][2] + a['se'][2]) / 2
            bands[int(z // 128)] = bands.get(int(z // 128), 0) + 1
        levels = sorted(k * 128 for k, c in bands.items() if c >= 10)
        zs = [(a['nw'][2] + a['se'][2]) / 2 for a in areas] or [0]
        print(f'  big: {len(areas)} areas, heights {min(zs):.0f}..{max(zs):.0f}, 128-unit levels with 10+ areas: {levels}')
        check(len(levels) >= 3 and max(zs) - min(zs) >= 256, f'big: floors of several heights covered: {levels}')
        linked = sum(1 for a in areas if a['links'])
        check(linked >= 0.9 * len(areas), f'big: areas joined to their neighbours: {linked} of {len(areas)}')
        ids = {a['id'] for a in areas}
        lads = head.get('ladders') or []
        joined = [l for l in lads if l['bottom_area'] in ids and l['tops'] and all(t in ids for t in l['tops'])]
        on_areas = {x for a in areas for x in a['ladders']}
        print(f'  big: {asked_ladders} ladder pieces in the map, {len(lads)} ladders in the .nav, {len(joined)} joined top and bottom')
        check(len(lads) > 0 and len(joined) == len(lads) and {l['id'] for l in lads} <= on_areas, f'big: every ladder joined to areas at its top and bottom: {len(joined)}/{len(lads)}')
        check(os.path.isfile(bgnav) and open(bgnav, 'rb').read() == open(bnav, 'rb').read(), f'big: the .nav went into the game with the map: {n.get("in_game")}')
        fit(e, 'build window, big map', OTHER)
        e.shot('8_job_big')
        e.key('Escape', frames=6)
        # «Остановить» while NavGen works
        before = open(bnav, 'rb').read()
        open_dialog(e)
        e.click('build:mode:draft', frames=4)
        e.click('build:go', frames=8)
        t0, j = time.time(), {}
        while time.time() - t0 < 900:
            j = status(e).get('job') or {}
            n = j.get('nav') or {}
            if n.get('state') == 'running' and (n.get('sec') or 0) >= 3 or n.get('state') not in (None, 'waiting', 'running'):
                break
            time.sleep(0.3)
        check(n.get('state') == 'running', f'big: NavGen is at work on the new build: {n.get("state")} {n.get("line")}')
        ok, r = e.try_call(cmd='compile', op='start', mode='draft', nav=False, install=False)
        check(not ok and 'навигация' in str(r), f'big: no new build while NavGen reads this one: {r}')
        e.click('job:nav:stop', frames=6)
        t0 = time.time()
        while time.time() - t0 < 60:
            j = status(e).get('job') or {}
            n = j.get('nav') or {}
            if n.get('state') not in ('waiting', 'running'):
                break
            time.sleep(0.3)
        e.settle(8)
        print('  big, stopped: nav', json.dumps(n, ensure_ascii=False))
        check(n.get('state') == 'failed' and any(w in (n.get('error') or '') for w in ('Остановлено', 'Stopped')),f'big: the step says it was stopped: {n.get("state")} {n.get("error")}')
        with open(bbsp, 'rb') as f:
            whole = f.read(4) == b'VBSP' and os.path.getsize(bbsp) == os.path.getsize(bgbsp)
        check(j.get('exit') == 0 and whole, f'big: the map is whole, beside the build and in the game: exit {j.get("exit")}')
        check(not glob.glob(f'{A.W}/out/{big}/*.rh_part') and not glob.glob(f'{GAME}/*.rh_part'), 'big: no half-written .nav left')
        check(open(bnav, 'rb').read() == before and read_nav(bnav)[0].get('whole'), 'big: the .nav from before is untouched')
        check(e.rect('job:nav:error') is not None, 'big: the build window says so')
        fit(e, 'build window, big map stopped', OTHER)
        e.shot('9_job_big_stopped')
        ok, r = e.try_call(cmd='compile', op='start', mode='draft', nav=False, install=False)
        check(ok, f'big: after the stop a new build starts: {r}')
        t0 = time.time()
        while ok and time.time() - t0 < 900 and (status(e).get('job') or {}).get('running', True):
            time.sleep(0.5)
    finally:
        e.stop()

if args.bundled and {'on', 'big'} & set(parts):
    check(os.path.normpath(NAVGEN) in A.log_text().replace('/', os.sep), f'the NavGen beside the editor ran, with no .NET on PATH: {NAVGEN}')

if not A.FAILS:
    shutil.rmtree(A.W + '/maps', ignore_errors=True)
    shutil.rmtree(GAME, ignore_errors=True)
A.finish()
