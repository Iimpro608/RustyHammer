"""A map whose file or folder has Russian letters, spaces or parentheses builds, and a failed build explains
itself in its window, through real input on «Собрать».

  owner [scale]   a copy of a real map named «…-копия-<stamp>(test).vmf» (with its .packs.json, own content and
                  the packs it uses) and a small map in the folder «Моя карта (тест)» are built as «Черновик» and
                  put «в игру» (a sandbox folder): the BSPs are whole maps under ASCII names, the window says the
                  game name;
  broken [scale]  a map with a block whose side has three points on one line: the window says which block, shows
                  the log's last lines, «Открыть журнал» names the log (nothing opens: the window is hidden),
                  «Скопировать ошибку» copies the text, «Выбрать блок» selects it; no text of the window is cut.

Env: WF_BN_SRC — the folder of the real map to copy (read only), WF_BN_EXE — the editor build to run.
Everything else lives in the sandbox WF_NM_SB/sbnew; nothing is written outside it.
Usage: buildname.py owner|broken [scale]. Exits nonzero on any failure."""
import glob, hashlib, json, os, re, shutil, struct, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
os.environ.setdefault('WF_NM_SB', 'C:/Users/user/AppData/Local/Temp/tmp/s/445744936329/scratchpad/buildname')
os.environ.setdefault('WF_CHECK_PORTS', '28461-28470')
from nmlib import *  # noqa: F401,F403,E402

what = sys.argv[1] if len(sys.argv) > 1 else 'owner'
scale = float(sys.argv[2]) if len(sys.argv) > 2 else 1.0
tag = f'bn_{what}{int(scale * 100)}'
SRC = os.environ.get('WF_BN_SRC', 'C:/Users/user/Documents/RustyHammer/maps/obschaya_karta')
OWNER_PACKS = os.path.join(os.path.dirname(os.path.dirname(SRC)), 'packs')
EXE_SRC = os.environ.get('WF_BN_EXE', 'C:/Users/user/Desktop/RustyHammer/target-c2/release/rusty-hammer.exe')
# the target folder is shared between branches: another branch's build can stand there
with open(EXE_SRC, 'rb') as _f:
    assert 'rh_ascii'.encode() in _f.read(), f'{EXE_SRC} is not a build of this branch; give WF_BN_EXE'
GAME_MAPS = W + '/game_maps'
CLIP = W + '/clip.txt'
SAFE = re.compile(r'^[a-z0-9_-]+$')


def bsp_ok(p):
    """A whole BSP: the VBSP head, a version the game reads, every lump inside the file, the entities lump with the
    world and a player start."""
    b = open(p, 'rb').read()
    if len(b) < 1036 or b[:4] != b'VBSP':
        return f'no VBSP head ({len(b)} bytes)'
    ver = struct.unpack_from('<i', b, 4)[0]
    if ver not in (19, 20, 21):
        return f'version {ver}'
    for i in range(64):
        off, ln = struct.unpack_from('<ii', b, 8 + 16 * i)
        if off < 0 or ln < 0 or off + ln > len(b):
            return f'lump {i} at {off}+{ln} past the end ({len(b)})'
    off, ln = struct.unpack_from('<ii', b, 8)
    ents = b[off:off + ln].decode('latin-1')
    if '"worldspawn"' not in ents or 'info_player_start' not in ents:
        return 'entities lump without the world or a player start'
    faces = struct.unpack_from('<ii', b, 8 + 16 * 7)[1] // 56
    return None if faces > 0 else 'no faces'


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def open_map(e, vmf):
    e.call(cmd='app', op='open', path=vmf, force=True)
    e.wait_loaded()
    no_tour(e)


def dialog(e):
    e.click('tool:Собрать', frames=10)
    e.wait_rect('build:go', timeout=30)
    t0 = time.time()
    # the plan is read in the background: «Собрать» waits for it
    while time.time() - t0 < 60 and (e.call(cmd='compile', op='status').get('plan') is None):
        e.settle(3)


def build_by_hand(e, install):
    dialog(e)
    e.click('build:mode:draft', frames=6)
    t0 = time.time()
    # «Положить в игру» is greyed until the plan names the game's folder
    while bool(e.call(cmd='compile', op='status').get('install')) != install and time.time() - t0 < 60:
        # a map with warnings pushes «После сборки» below the dialog's fold: wheeled into sight as a hand would
        for _ in range(12):
            r, go, mode = e.rect('build:install'), e.rect('build:go'), e.rect('build:mode:draft')
            # the dialog's footer is «Собрать» and, for a map with models to pack, a strip above it
            if not (r and go and mode) or r[3] < go[1] - 90:
                break
            e.inp({'move': [(mode[0] + mode[2]) / 2, (mode[1] + mode[3]) / 2]}, {'wheel': -2}, frames=6)
        e.click('build:install', frames=8)
        e.settle(6)
    st = e.call(cmd='compile', op='status')
    if bool(st.get('install')) != install:
        print(e.shot('install_stuck'), e.rect('build:install'))
    check(bool(st.get('install')) == install, f'«Положить в игру» is {"on" if install else "off"}: {st.get("install")}, plan to {(st.get("plan") or {}).get("install_to")}')
    e.click('build:go', frames=10)
    t0 = time.time()
    while time.time() - t0 < 1800:
        job = e.call(cmd='compile', op='status').get('job')
        if job and not job['running']:
            e.settle(8)
            return e.call(cmd='compile', op='status')['job']
        time.sleep(1.0)
    raise RuntimeError('build did not finish in 30 min')


def fits(e, where):
    """No text of the build window cut or lying over another."""
    e.settle(4)
    time.sleep(0.2)
    ui = e.ui()
    win = (ui.get('rects') or {}).get('job:win')
    t = ui.get('texts') or {}
    inside = lambda r: win and r and r[0] >= win[0] - 1 and r[1] >= win[1] - 1 and r[2] <= win[2] + 1 and r[3] <= win[3] + 1
    cut = [c['text'] for c in t.get('cut') or [] if inside(c.get('rect')) or inside(c.get('box'))]
    over = [f"{o['a']} / {o['b']}" for o in t.get('overlap') or [] if inside(o.get('a_rect'))]
    check(win is not None, f'{where}: the build window is on screen')
    check(not cut, f'{where}: no text of the window is cut: {cut}')
    check(not over, f'{where}: no two texts of the window overlap: {over}')


def fresh():
    shutil.rmtree(W, ignore_errors=True)
    os.makedirs(MAPS, exist_ok=True)
    os.makedirs(GAME_MAPS, exist_ok=True)
    install_copy(EXE_SRC)


def editor():
    return Ed(tag, scale=scale, extra_env={'WF_OUT_DIR': None, 'WF_INSTALL_DIR': GAME_MAPS, 'WF_LAUNCH_DRY': '1', 'WF_CLIPBOARD_TEXT_FILE': CLIP, 'WF_SCALE': str(scale)})


def owner():
    fresh()
    folder = MAPS + '/' + os.path.basename(SRC)
    os.makedirs(folder)
    vmfs = [f for f in os.listdir(SRC) if f.endswith('(test).vmf')]
    check(len(vmfs) == 1, f'the map to copy is there: {vmfs}')
    stem = vmfs[0][:-4]
    src_digest = hashlib.sha256(open(os.path.join(SRC, vmfs[0]), 'rb').read()).hexdigest()
    for f in os.listdir(SRC):
        if f.startswith(stem) or f.startswith('.' + stem):
            shutil.copy2(os.path.join(SRC, f), folder)
    if os.path.isdir(SRC + '/content'):
        shutil.copytree(SRC + '/content', folder + '/content')
    # the library beside the sandbox's settings: the packs the map names, with their own on/off state
    for d in glob.glob(os.path.join(OWNER_PACKS, '*')):
        if os.path.isdir(d) and not os.path.basename(d).startswith('.'):
            shutil.copytree(d, W + '/packs/' + os.path.basename(d))
    vmf = folder + '/' + vmfs[0]
    # a small map in a folder with Russian letters, a space and parentheses
    cyr = MAPS + '/Моя карта (тест)'
    os.makedirs(cyr)
    shutil.copy2(os.path.join(HERE, 'fixtures', 'buildname_box.vmf'), cyr + '/Моя карта (тест).vmf')

    e = editor()
    try:
        e.settle(10)
        results = {}
        for label, path in (('owner', vmf), ('folder', cyr + '/Моя карта (тест).vmf')):
            open_map(e, path)
            job = build_by_hand(e, install=True)
            print(e.shot(f'{label}_done'))
            fits(e, label)
            err = job.get('error')
            check(job['exit'] == 0 and not err, f'{label}: the draft build went through: exit {job["exit"]}, {err and err.get("ru")}')
            if err:
                print('  tail:', *err.get('tail') or [], sep='\n    ')
            fin = job.get('finished') or {}
            name = fin.get('map') or ''
            check(SAFE.match(name) is not None, f'{label}: the game name is plain Latin: {name!r}')
            check(job.get('game_name') == name, f'{label}: the window says the game name: {job.get("game_name")!r} / {job["shown"].get("game_name")!r}')
            check(e.rect('job:game_name') is not None, f'{label}: the game name line is on the window')
            out = os.path.join(os.path.dirname(path), 'out', name + '.bsp')
            check(os.path.normcase(os.path.abspath(fin.get('out', ''))) == os.path.normcase(os.path.abspath(out)), f'{label}: the BSP is in the build folder: {fin.get("out")}')
            bad = bsp_ok(out) if os.path.isfile(out) else 'missing'
            check(bad is None, f'{label}: {out} is a whole map: {bad or "ok"}')
            inst = os.path.join(GAME_MAPS, name + '.bsp')
            check(os.path.isfile(inst) and open(inst, 'rb').read() == open(out, 'rb').read(), f'{label}: the same map is «в игре» as {name}.bsp')
            results[label] = (name, os.path.getsize(out) if os.path.isfile(out) else 0)
            e.key('Escape', frames=4)
        print('  built:', results)
        log = log_text()
        check('путь для программ сборки' in log, 'the folder with Russian letters was reached through an ASCII path (log)')
        check(hashlib.sha256(open(os.path.join(SRC, vmfs[0]), 'rb').read()).hexdigest() == src_digest, 'the original map is byte for byte as it was')
        left = glob.glob(W + '/**/.rh_build/*', recursive=True)
        check(not left, f'no work folders left: {left}')
    finally:
        e.stop()


def broken():
    fresh()
    folder = MAPS + '/broken'
    os.makedirs(folder)
    text = open(os.path.join(HERE, 'fixtures', 'buildname_box.vmf'), encoding='utf-8').read()
    # block 2 (the floor): its top side through three points on one line
    bad = text.replace('"plane" "(-256 256 0) (256 256 0) (256 -256 0)"', '"plane" "(-256 256 0) (0 256 0) (256 256 0)"', 1)
    assert bad != text
    vmf = folder + '/Сломанная карта (тест).vmf'
    open(vmf, 'w', encoding='utf-8').write(bad)
    e = editor()
    try:
        e.settle(10)
        open_map(e, vmf)
        job = build_by_hand(e, install=False)
        print(e.shot('card'))
        err = job.get('error') or {}
        ru = err.get('ru') or ''
        print('  said:', ru)
        check(job['exit'] != 0, f'the build failed: exit {job["exit"]}')
        check('блока №2' in ru and 'не сказав почему' not in ru, f'the window says which block: {ru}')
        tail = err.get('tail') or []
        check(any('bad normal' in l for l in tail), f'the log\'s last lines are on the window: {tail}')
        log = err.get('log') or ''
        check(os.path.isfile(log) and 'bad normal' in open(log, encoding='utf-8', errors='replace').read(), f'the named log is there and says it: {log}')
        for r in ('job:error', 'job:tail', 'job:open_log', 'job:copy_error', 'job:brush'):
            check(e.rect(r) is not None, f'{r} is on the window')
        fits(e, 'card')
        # «Открыть журнал»: the hidden window only notes the file
        e.click('job:open_log', frames=8)
        st = e.call(cmd='compile', op='status')
        check(st.get('opened_log') and os.path.normcase(st['opened_log']) == os.path.normcase(log), f'«Открыть журнал» opens the log: {st.get("opened_log")}')
        # «Скопировать ошибку»
        if os.path.exists(CLIP):
            os.remove(CLIP)
        e.click('job:copy_error', frames=8)
        got = open(CLIP, encoding='utf-8').read() if os.path.exists(CLIP) else ''
        check(ru in got and 'bad normal' in got and log in got, f'«Скопировать ошибку» copies the text, the lines and the log: {got[:120]!r}')
        print(e.shot('card_copied'))
        # «Выбрать блок 2»
        e.click('job:brush', frames=12)
        e.settle(10)
        ids = e.call(cmd='brush', op='info').get('ids') or []
        check(2 in ids, f'«Выбрать блок» selects block 2: {ids}')
        print(e.shot('block_selected'))
    finally:
        e.stop()


{'owner': owner, 'broken': broken}[what]()
finish()
