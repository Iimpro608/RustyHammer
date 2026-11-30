"""A build never writes over the owner's files, through real input on «Собрать»:
  A) a project whose output folder is the map's own folder (written in the .rhproj, as an older project or a hand
     edit can have it): an «Область» build leaves the map file byte for byte and puts nothing beside it; the build
     says why in plain Russian; choosing the map's folder as output in «Настройки сборки» is refused too;
  B) the usual output folder: an «Область» build publishes the map there and leaves no cut map, no work files;
     a «Полная» build cancelled midway leaves the last good map byte for byte.
Usage: newmap_buildsafe.py [scale]. Exits nonzero on any failure."""
import glob, hashlib, json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmbs{int(scale * 10)}'


def digest(p):
    return hashlib.sha256(open(p, 'rb').read()).hexdigest()


def listing(d):
    return sorted(os.path.relpath(os.path.join(a, f), d).replace('\\', '/') for a, _, fs in os.walk(d) for f in fs)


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


def dialog(e):
    e.click('tool:Собрать', frames=10)
    t0 = time.time()
    while time.time() - t0 < 20:
        if e.rect('build:go') or e.rect('build:mode:area'):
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


def make_map(e, name):
    e.call(cmd='new_map', name=name, size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    no_tour(e)
    return e.app()['map'].replace('\\', '/')


shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
install_copy()
# without WF_OUT_DIR the project's own output folder decides, as for the owner
e = Ed(tag, scale=scale, extra_env={'WF_OUT_DIR': None, 'WF_INSTALL_DIR': W + '/game_maps', 'WF_LAUNCH_DRY': '1'})
try:
    e.settle(10)
    # A) output = the map's own folder, written in the project file
    vmf = make_map(e, 'Сейф')
    folder = os.path.dirname(vmf)
    e.call(cmd='app', op='close', force=True)
    e.settle(4)
    proj = glob.glob(folder + '/*.rhproj')[0]
    p = json.load(open(proj, encoding='utf-8'))
    p['output'] = '.'
    json.dump(p, open(proj, 'w', encoding='utf-8'), ensure_ascii=False, indent=2)
    before, files0 = digest(vmf), listing(folder)
    e.call(cmd='app', op='open', path=vmf, force=True)
    e.wait_loaded()
    no_tour(e)
    e.call(cmd='camera', pos=[300, -200, 1400], ang=[20, 90])
    e.settle(6)
    st = dialog(e)
    e.click('build:mode:area') if e.rect('build:mode:area') else None
    print(e.shot('a_dialog'))
    if e.rect('build:go'):
        e.click('build:go', frames=8)
        t0 = time.time()
        while time.time() - t0 < 120:
            job = e.call(cmd='compile', op='status').get('job')
            if not job or not job['running']:
                break
            time.sleep(0.5)
    e.settle(6)
    print(e.shot('a_after'))
    st = e.call(cmd='compile', op='status')
    job = st.get('job') or {}
    check(digest(vmf) == before, 'A: the map file is byte for byte as before the build')
    check(listing(folder) == files0, f'A: nothing new beside the map: {sorted(set(listing(folder)) - set(files0))}')
    said = json.dumps(st.get('plan', {}).get('missing'), ensure_ascii=False) + json.dumps((job.get('error') or {}).get('ru'), ensure_ascii=False)
    check('папк' in said and 'карт' in said, f'A: the build says why in plain Russian: {said}')
    e.key('Escape', frames=4)
    # choosing the map's folder in «Настройки сборки» is refused the same way
    try:
        e.call(cmd='project', op='pick_result', what='output', path=folder)
        got = e.call(cmd='project', op='get').get('output_abs') or ''
        check(os.path.normcase(os.path.abspath(got)) != os.path.normcase(os.path.abspath(folder)), f'A: the map folder is not taken as output: {got}')
    except RuntimeError as x:
        check('папк' in str(x), f'A: the map folder is refused as output: {x}')

    # B) the usual output: <map folder>/out
    e.call(cmd='app', op='close', force=True)
    e.settle(4)
    vmf = make_map(e, 'Сейф два')
    folder = os.path.dirname(vmf)
    name = os.path.splitext(os.path.basename(vmf))[0]
    out = folder + '/out'
    before = digest(vmf)
    e.call(cmd='camera', pos=[300, -200, 1400], ang=[20, 90])
    e.settle(6)
    dialog(e)
    e.click('build:mode:area')
    e.click('build:go', frames=8)
    job = wait_job(e)
    print(e.shot('b_area'))
    check(job['exit'] == 0 and not job['error'], f'B: area build: exit {job["exit"]}, {job["error"]}')
    bsp = (job.get('finished') or {}).get('out', '').replace('\\', '/')
    check(bsp == f'{out}/{name}.bsp' and os.path.isfile(bsp), f'B: the map is published in the output folder: {bsp}')
    check(digest(vmf) == before, 'B: the map file is byte for byte as before the build')
    left = listing(out)
    check(not any(f.endswith('.vmf') for f in left), f'B: no cut map left in the output folder: {left}')
    check(os.path.isfile(f'{out}/vbsp.log'), f'B: the compilers\' logs are beside the map: {left}')
    good = digest(bsp)
    e.key('Escape', frames=4)

    # a full build stopped midway: the last good map stays as it was
    dialog(e)
    e.click('build:mode:full')
    e.click('build:go', frames=8)
    t0 = time.time()
    while time.time() - t0 < 60 and not e.rect('build:cancel'):
        e.settle(2)
    while time.time() - t0 < 60 and 'vbsp' not in ((e.call(cmd='compile', op='status').get('job') or {}).get('done') or {}):
        time.sleep(0.2)
    e.click('build:cancel', frames=6)
    job = wait_job(e)
    print(e.shot('b_cancel'))
    check(job['exit'] != 0, f'B: the full build was stopped: exit {job["exit"]}')
    check(os.path.isfile(bsp) and digest(bsp) == good, 'B: the last good map is byte for byte as it was')
    check(digest(vmf) == before, 'B: the map file is still as before')
    check(not any(f.endswith('.vmf') for f in listing(out)), f'B: no cut or copy of the map in the output folder: {listing(out)}')
finally:
    e.stop()

print('all ok' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
