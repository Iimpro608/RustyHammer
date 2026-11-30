"""«Новая карта» → «Собрать» → «Положить в игру» as a beginner, through input, with the game folder missing, wrong
and right. Every refusal names the next step; nothing goes into the real game (WF_INSTALL_DIR is a sandbox folder,
WF_LAUNCH_DRY stops the game start). Folder choices come back through `project pick_result`, as the system's folder
dialog returns them.
  1) no Garry's Mod found (WF_GMOD empty, as without Steam): the build window says to choose the game folder,
     «Собрать» stays off, «Настройки сборки…» opens the settings with the game line;
  2) a wrong folder chosen: «нет Garry's Mod» and what to choose; then the right folder: the reason goes, the map
     builds and lands in the (sandbox) game folder, «Открыть в игре» says what it would run;
  3) the game folder cannot take the map (a file where its maps folder should be): the build says the map is built,
     why it is not in the game and what to do.
Usage: newmap_install.py [scale]. Exits nonzero on any failure."""
import glob, json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
s10 = int(scale * 10)
REAL = next((g for g in glob.glob('C:/Program Files (x86)/Steam/steamapps/common/GarrysMod') + glob.glob('*:/SteamLibrary/steamapps/common/GarrysMod') if os.path.isfile(g + '/garrysmod/gameinfo.txt')), None)
GAME = W + '/game_maps'
NEXT = ('Укажите', 'выберите', 'Выберите', 'нажмите', 'Нажмите', 'проверьте', 'Проверьте', 'Запустите')


def says_next(t):
    return bool(t) and any(w in t for w in NEXT)


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    t0 = time.time()
    while time.time() - t0 < 6 and e.ui().get('help'):
        e.key('Escape', frames=6)
    e.settle(4)


def new_map(e, name):
    e.click('start:new', frames=6)
    e.click('newmap:name')
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': name}, frames=4)
    e.click('newmap:size:small')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    no_tour(e)
    return e.app()['map'].replace('\\', '/')


def dialog(e):
    e.click('tool:Собрать', frames=10)
    t0 = time.time()
    while time.time() - t0 < 20:
        if e.rect('build:mode:draft'):
            e.settle(4)
            return e.call(cmd='compile', op='status')
        e.settle(3)
    raise RuntimeError('no build dialog')


def wait_job(e, timeout=900):
    t0 = time.time()
    while time.time() - t0 < timeout:
        job = e.call(cmd='compile', op='status').get('job')
        if job and not job['running']:
            e.settle(6)
            return e.call(cmd='compile', op='status')['job']
        time.sleep(0.5)
    raise RuntimeError('build did not finish')


def fresh(tag, extra):
    shutil.rmtree(MAPS, ignore_errors=True)
    shutil.rmtree(W + '/lad', ignore_errors=True)
    shutil.rmtree(GAME, ignore_errors=True)
    for f in ('settings.json', 'prefs.json'):
        if os.path.exists(f'{W}/{f}'):
            os.remove(f'{W}/{f}')
    install_copy()
    env = {'WF_INSTALL_DIR': GAME, 'WF_LAUNCH_DRY': '1'}
    env.update(extra)
    e = Ed(tag, scale=scale, extra_env=env)
    e.settle(10)
    return e


check(REAL is not None, f'Garry\'s Mod for the right-folder case: {REAL}')

# 1) and 2): no game, a wrong one, then the right one, in one sitting
e = fresh(f'nmin_a{s10}', {'WF_GMOD': ''})
try:
    new_map(e, 'В игру')
    st = dialog(e)
    miss = (st.get('plan') or {}).get('missing') or []
    print(e.shot('none'))
    check(any('Garry' in m and says_next(m) for m in miss), f'1: no game found, and what to do: {miss}')
    check(e.rect('build:settings') is not None, '1: «Настройки сборки…» is offered beside the reason')
    e.click('build:go', frames=6) if e.rect('build:go') else None
    check(not e.call(cmd='compile', op='status').get('job'), '1: «Собрать» does not start without the game')
    e.click('build:settings', frames=10)
    t0 = time.time()
    while time.time() - t0 < 10 and not e.rect('buildset:game'):
        e.settle(3)
    print(e.shot('settings'))
    check(e.rect('buildset:game') is not None, '1: the settings open on the game line')
    g = e.call(cmd='build_settings')
    check(not g.get('ok') and any(says_next(m.get('ru')) for m in g.get('missing') or []), f'1: the settings say what to choose: {g.get("missing")}')

    os.makedirs(W + '/nogame', exist_ok=True)
    e.call(cmd='project', op='pick_result', what='game', path=W + '/nogame')
    e.settle(6)
    g = e.call(cmd='build_settings')
    print(e.shot('wrong'))
    check(any('нет Garry' in (m.get('ru') or '') and says_next(m.get('ru')) for m in g.get('missing') or []), f'2: a wrong folder: what is wrong and what to choose: {g.get("missing")}')

    # a beginner may well open one folder too deep and pick garrysmod inside GarrysMod
    e.call(cmd='project', op='pick_result', what='game', path=REAL + '/garrysmod')
    e.settle(6)
    g = e.call(cmd='build_settings')
    same = os.path.normcase(os.path.normpath(g.get('game') or '')) == os.path.normcase(os.path.normpath(REAL + '/garrysmod'))
    check(g.get('ok') and same, f'2: the right folder, even the inner garrysmod, takes away the reason: {g.get("game")} {g.get("missing")}')
    print(e.shot('right'))
    e.key('Escape', frames=4)
    e.key('Escape', frames=4)
    st = dialog(e)
    check(not (st.get('plan') or {}).get('missing'), f'2: the build window has nothing missing: {(st.get("plan") or {}).get("missing")}')
    e.click('build:mode:draft')
    e.click('build:install', frames=4)
    e.click('build:launch', frames=4)
    st = e.call(cmd='compile', op='status')
    check(st['install'] and st['launch'], f'2: into the game and open ticked: {st["install"]} {st["launch"]}')
    print(e.shot('ticked'))
    e.click('build:go', frames=8)
    job = wait_job(e)
    print(e.shot('installed'))
    name = os.path.splitext(os.path.basename(e.app()['map']))[0]
    inst = ((job.get('finished') or {}).get('installed') or '').replace('\\', '/')
    check(job['exit'] == 0 and inst == f'{GAME}/{name}.bsp' and os.path.isfile(inst), f'2: built and put into the game folder: exit {job["exit"]} {inst} {job.get("error")}')
    check((job.get('launched') or '').startswith('не запускалось (проверка)'), f'2: «Открыть в игре» got as far as the start: {job.get("launched")}')
    check(not glob.glob(GAME + '/*.rh_part'), '2: no half-copied map left in the game folder')
finally:
    e.stop()

# 3) the game folder cannot take the map
blocker = W + '/blocked_game'
shutil.rmtree(blocker, ignore_errors=True)
os.makedirs(blocker, exist_ok=True)
open(blocker + '/maps', 'w').write('a file where the maps folder should be')
e = fresh(f'nmin_b{s10}', {'WF_INSTALL_DIR': blocker + '/maps'})
try:
    new_map(e, 'Не в игру')
    dialog(e)
    e.click('build:mode:draft')
    e.click('build:install', frames=4)
    e.click('build:go', frames=8)
    job = wait_job(e)
    print(e.shot('blocked'))
    err = (job.get('error') or {}).get('ru') or ''
    out = ((job.get('finished') or {}) or {}).get('out')
    name = os.path.splitext(os.path.basename(e.app()['map']))[0]
    # the checks' build folder is WF_OUT_DIR/<map>
    built = glob.glob(f'{W}/out/{name}/{name}.bsp')
    check(job['exit'] != 0 and 'собрана' in err and says_next(err), f'3: the map is built, why not in the game and what to do: {err}')
    check(built, f'3: the built map is kept in the build folder: {built}')
    check(open(blocker + '/maps').read().startswith('a file'), '3: what stood in the way is untouched')
finally:
    e.stop()

print('all ok' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
