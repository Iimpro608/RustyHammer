"""«Упаковать карту для отправки» through real input. A sandbox folder plays an addon only this computer has: a model
(the game's crate under another name), a wall material with its texture, a sky of six sides, a sound and a particle
file. The folder is mounted in the project; a new map uses all of them (the sky through the saved file, as a map
from elsewhere would have it) and a sound that is nowhere. «Собрать» → «Черновик» puts every one of them into the
map itself: the BSP's pak lump is read back here and each file must be there byte for byte, with the particle
manifest, and the build names the sound that is nowhere. Файл → «Упаковать карту для отправки…» then finds nothing
left to put in, says the map is a draft and lists the missing sound with the thing that names it, also after the
map is closed and opened again.
Usage: newmap_sendpack.py [scale]. Exits nonzero on any failure."""
import glob, io, os, shutil, struct, sys, time, wave, zipfile

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403
import vpkread

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nms{int(scale * 10)}'
ADDON = W + '/rh_addon'
for d in (MAPS, W + '/lad', W + '/out', ADDON):
    shutil.rmtree(d, ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
install_copy()

GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod'
VPKS = glob.glob(GAME + '/sourceengine/*_dir.vpk') + glob.glob(GAME + '/garrysmod/*_dir.vpk')
SIDES = ['rt', 'lf', 'bk', 'ft', 'up', 'dn']
GHOST = 'rh_nowhere/ghost.wav'


def from_game(rel):
    v, idx = vpkread.find(VPKS, rel)
    if not v:
        raise RuntimeError(f'not in the game: {rel}')
    return vpkread.read(v, idx, rel)


def put(rel, data):
    p = f'{ADDON}/{rel}'
    os.makedirs(os.path.dirname(p), exist_ok=True)
    open(p, 'wb').write(data if isinstance(data, bytes) else data.encode())
    return rel


def make_addon():
    own = []
    for ext in ['mdl', 'vvd', 'dx90.vtx', 'dx80.vtx', 'sw.vtx', 'phy']:
        try:
            own.append(put(f'models/rh_pack/crate.{ext}', from_game(f'models/props_junk/wood_crate001a.{ext}')))
        except RuntimeError:
            pass
    own.append(put('materials/rh_pack/wall.vmt', '"LightmappedGeneric"\n{\n\t"$basetexture" "rh_pack/wall"\n}\n'))
    own.append(put('materials/rh_pack/wall.vtf', from_game('materials/tile/tilefloor021a.vtf')))
    for s in SIDES:
        own.append(put(f'materials/skybox/rh_sky{s}.vmt', f'"UnlitGeneric"\n{{\n\t"$basetexture" "skybox/rh_sky{s}"\n\t"$nofog" 1\n}}\n'))
        own.append(put(f'materials/skybox/rh_sky{s}.vtf', from_game(f'materials/skybox/sky_day01_01{s}.vtf')))
    buf = io.BytesIO()
    with wave.open(buf, 'wb') as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(22050)
        w.writeframes(bytes(4410))
    own.append(put('sound/rh_pack/hum.wav', buf.getvalue()))
    own.append(put('particles/rh_pack.pcf', b'<!-- dmx encoding binary 2 format pcf 1 -->\n\0rh_spark\0DmeParticleSystemDefinition\0'))
    return own


def save(e):
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = e.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            return s
        time.sleep(0.2)
    raise RuntimeError('save did not finish')


def no_tour(e):
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(4)


def close_map(e):
    e.click('menu:Файл', frames=6)
    e.click('file:file.close', frames=10)
    t0 = time.time()
    while not e.app().get('start_screen') and time.time() - t0 < 30:
        e.settle(3)


def reopen(e):
    e.click('recent:0', frames=6)
    e.wait_loaded()
    no_tour(e)


def build(e, shot):
    e.click('tool:Собрать', frames=10)
    t0 = time.time()
    while not e.rect('build:go') and time.time() - t0 < 20:
        e.settle(3)
    e.click('build:mode:draft')
    e.click('build:go', frames=8)
    t0 = time.time()
    job = None
    while time.time() - t0 < 600:
        job = e.call(cmd='compile', op='status')['job']
        if job and not job['running']:
            break
        time.sleep(0.5)
    e.settle(6)
    print(e.shot(shot))
    return job


def open_window(e):
    e.click('menu:Файл', frames=6)
    e.click('file:sendpack', frames=10)
    e.settle(6)
    return e.call(cmd='send_pack')


def pak(bsp):
    b = open(bsp, 'rb').read()
    o, n = struct.unpack_from('<ii', b, 8 + 40 * 16)
    z = zipfile.ZipFile(io.BytesIO(b[o:o + n]))
    return {i.filename.lower(): z.read(i) for i in z.infolist()}


own = make_addon()
print('addon files', len(own))
e = Ed(tag, scale=scale)
try:
    e.settle(10)
    e.call(cmd='new_map', name='посылка', size='small', ground='grass', time='day', dir=MAPS, force=True)
    e.wait_loaded()
    path = e.app()['map']
    no_tour(e)
    e.call(cmd='project', op='mount_add', kind='folder', path=ADDON)
    e.call(cmd='project', op='apply')
    e.wait_loaded()
    no_tour(e)

    e.call(cmd='brush', op='box', lo=[-128, 128, 0], hi=[128, 160, 128], material='RH_PACK/WALL')
    e.call(cmd='brush', op='clear')
    e.call(cmd='place', model='models/rh_pack/crate.mdl', pos=[0, 0, 0])
    e.call(cmd='place', **{'class': 'ambient_generic', 'pos': [64, 0, 32], 'ground': False, 'kv': {'message': 'rh_pack/hum.wav', 'targetname': 'hum'}})
    e.call(cmd='place', **{'class': 'ambient_generic', 'pos': [-64, 0, 32], 'ground': False, 'kv': {'message': GHOST, 'targetname': 'ghost'}})
    e.call(cmd='place', **{'class': 'info_particle_system', 'pos': [0, 64, 32], 'ground': False, 'kv': {'effect_name': 'rh_spark', 'start_active': '1'}})
    e.call(cmd='select', clear=True)
    save(e)
    close_map(e)
    t = open(path, encoding='utf-8', newline='').read()
    i = t.index('"skyname" "') + len('"skyname" "')
    t = t[:i] + 'rh_sky' + t[t.index('"', i):]
    open(path, 'w', encoding='utf-8', newline='').write(t)
    reopen(e)

    st = open_window(e)
    plan = (st.get('plan') or {})
    check(st['open'] and 'Карта ещё не собрана' in (plan.get('error') or ''), f'before a build the window says to build first: {plan}')
    check(e.rect('send:build') is not None, '…with a «Собрать карту» button')
    print(e.shot('not_built'))
    e.call(cmd='send_pack', op='close')

    job = build(e, 'built')
    check(job and job['exit'] == 0, f'the draft builds: {job and job.get("exit")} {job and job.get("error")}')
    out_bsp = ((job or {}).get('finished') or {}).get('out') or ''
    e.click('job:close', frames=6)
    before = pak(out_bsp)

    # the build itself put every file of the addon the map uses into it
    want = [r.lower() for r in own]
    for r in want:
        src = open(f'{ADDON}/{r}', 'rb').read()
        check(before.get(r) == src, f'the build put it in byte for byte: {r}')
    man = before.get('maps/посылка_particles.txt') or next((v for k, v in before.items() if k.endswith('_particles.txt')), None)
    check(man is not None and b'particles/rh_pack.pcf' in man, f'the particle manifest is in the map: {[k for k in before if k.endswith(".txt")]}')
    left = ((((job or {}).get('pak') or {}).get('addons') or {}).get('left')) or []
    check([l['rel'] for l in left] == [f'sound/{GHOST}'] and 'тишину' in left[0]['see'], f'the build says the sound that is nowhere: {left}')

    st = open_window(e)
    plan = st.get('plan') or {}
    items = {i['rel']: i for i in plan.get('items', [])}
    print('items', sorted(items))
    print('missing', plan.get('missing'))
    print('base', plan.get('base'), 'packed', plan.get('packed'), 'bytes', plan.get('bytes'))
    check(not items and plan.get('packed', 0) >= len(want), f'the window finds nothing left to put in: {sorted(items)} packed {plan.get("packed")}')
    check(st.get('draft') is True and e.rect('send:draft') is not None, 'the window says the map is a draft')
    miss = [m for m in plan.get('missing', []) if m['rel'] == f'sound/{GHOST}']
    check(len(miss) == 1 and 'звук вещи' in miss[0]['why'], f'the missing sound is listed with what names it: {plan.get("missing")}')
    check(plan.get('base', 0) > 0, f'game files are counted, not listed: {plan.get("base")}')
    check(e.rect('send:head') is not None, 'the window shows its head line')
    print(e.shot('plan'))
    e.click('send:again', frames=8)
    check(not (e.call(cmd='send_pack').get('plan') or {}).get('items'), '«Проверить снова»: still nothing to put in')

    e.call(cmd='send_pack', op='close')
    close_map(e)
    reopen(e)
    st = open_window(e)
    plan = st.get('plan') or {}
    check(not plan.get('items') and len(plan.get('missing', [])) == 1, f'opened again: nothing to put in, the missing sound still said: {len(plan.get("items", []))} {plan.get("missing")}')
    print(e.shot('reopened'))
    e.click('send:again', frames=4)
finally:
    e.stop()
finish()
