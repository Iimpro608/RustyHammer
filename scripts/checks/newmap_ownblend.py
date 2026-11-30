"""Grounds the game has no blend for (snow, sand) get the map's own blend, through real input: «Новая карта» on that
ground, the surface under the cursor is named for the owner («Рельеф · снег»), a «Черновик» build carries the blend
inside the BSP (pakfile) byte for byte, and after save, close and reopen the ground is still that blend.
Usage: newmap_ownblend.py [scale]. Exits nonzero on any failure."""
import io, os, shutil, struct, sys, time, zipfile

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
GROUNDS = {'snow': ('Снег', 'снег'), 'sand': ('Песок', 'песок')}


def pakfile(path):
    data = open(path, 'rb').read()
    ofs, ln = struct.unpack_from('<ii', data, 8 + 40 * 16)
    return zipfile.ZipFile(io.BytesIO(data[ofs:ofs + ln]))


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    # the first map of a fresh profile opens «Как пользоваться» over the view
    t0 = time.time()
    while time.time() - t0 < 6 and e.ui().get('help'):
        e.key('Escape', frames=6)
    e.settle(4)


def surface_text(e):
    """The label of the ground under the cursor, off the middle of the view where the spawn icon stands."""
    v = e.ui()['view_rect']
    zm = e.ui().get('zoom') or 1
    cx, cy = (v[0] * 0.7 + v[2] * 0.3) * zm, (v[1] * 0.7 + v[3] * 0.3) * zm
    t0 = time.time()
    while time.time() - t0 < 6:
        e.inp({'move': [cx + 1, cy]}, {'sleep': 60}, {'move': [cx, cy]}, {'sleep': 150}, frames=4)
        s = e.ui().get('surface') or {}
        if s.get('kind') == 'terrain':
            return s.get('text')
        e.settle(3)
    return None


def wait_job(e, timeout=900):
    t0 = time.time()
    while time.time() - t0 < timeout:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            e.settle(6)
            return e.call(cmd='compile', op='status')['job']
        time.sleep(1)
    raise RuntimeError('build did not finish')


for key, (title, word) in GROUNDS.items():
    tag = f'nmob_{key}{int(scale * 10)}'
    shutil.rmtree(MAPS, ignore_errors=True)
    shutil.rmtree(W + '/lad', ignore_errors=True)
    shutil.rmtree(W + '/out', ignore_errors=True)
    install_copy()
    e = Ed(tag, scale=scale)
    try:
        e.settle(10)
        e.click('start:new', frames=6)
        e.click('newmap:name')
        e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': f'Свой {word}'}, frames=4)
        e.click('newmap:size:small')
        e.click(f'newmap:ground:{key}')
        e.click('newmap:time:day')
        print(e.shot('card'))
        e.click('newmap:create', frames=6)
        e.wait_loaded()
        vmf = e.app()['map'].replace('\\', '/')
        folder = os.path.dirname(vmf)
        no_tour(e)
        mat = next(l.split('"')[3] for l in open(vmf, encoding='utf-8') if '"material"' in l and 'rh_' in l)
        rel = f'materials/{mat.lower()}.vmt'
        own = open(f'{folder}/content/{rel}', 'rb').read()
        check(b'snowfloor001a' in own if key == 'snow' else b'sandfloor009a' in own, f'{key}: own blend {rel}')

        e.call(cmd='camera', pos=[0, -900, 700], ang=[40, 90])
        e.settle(8)
        text = surface_text(e)
        check(text == f'Рельеф · {word}', f'{key}: the ground under the cursor is named for the owner: {text!r}')
        print(e.shot('hover'))

        e.click('tool:Собрать', frames=10)
        t0 = time.time()
        while time.time() - t0 < 20 and not e.rect('build:go'):
            e.settle(3)
        e.click('build:mode:draft')
        check(e.call(cmd='compile', op='status')['mode'] == 'draft', f'{key}: «Черновик» chosen')
        e.click('build:go', frames=8)
        job = wait_job(e)
        print(e.shot('built'))
        check(job['exit'] == 0 and not job['error'], f'{key}: draft build: exit {job["exit"]}, {job["error"]}, stages {job["stages"]}')
        out = (job.get('finished') or {}).get('out') or ''
        z = pakfile(out)
        names = [n.lower() for n in z.namelist()]
        check(rel in names, f'{key}: the blend is in the BSP pakfile: {names}')
        if rel in names:
            check(z.read(z.namelist()[names.index(rel)]) == own, f'{key}: packed byte for byte')
        check(not any(n.startswith(f'materials/{mat.lower().split("/")[0]}/') and n.endswith('.vtf') for n in names), f'{key}: no texture of ours packed, the game has both')
        check('names.json' not in names, f'{key}: the owner\'s names stay out of the map')
        e.key('Escape', frames=4)

        # save, close and open again: the ground is still the own blend, named the same
        e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=6)
        t0 = time.time()
        while time.time() - t0 < 60 and e.call(cmd='status').get('unsaved'):
            time.sleep(0.3)
        e.call(cmd='app', op='close', force=True)
        e.settle(6)
        e.call(cmd='app', op='open', path=vmf)
        e.wait_loaded()
        no_tour(e)
        e.call(cmd='camera', pos=[0, -900, 700], ang=[40, 90])
        e.settle(8)
        text = surface_text(e)
        check(text == f'Рельеф · {word}', f'{key}: after reopen still {text!r}')
        print(e.shot('reopen'))
    finally:
        e.stop()

print('all ok' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
