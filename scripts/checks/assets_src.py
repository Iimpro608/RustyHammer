"""«Ресурсы проекта», ready Source files through real input. A model dropped by its .mdl alone comes in with its
parts and its own material, by the path in its header. A model without its parts, a model without its material and
a 48 kHz sound are refused with reasons; a 22 kHz sound comes in. The model is put on the floor from the tab, stands
as prop_static, and the build carries it: static prop lump and pak read back. A second map that names files nobody
has shows them red in «Не хватает», and an unused resource is removed through its menu.
Usage: assets_src.py [scale]"""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'src_{str(scale).replace(".", "")}'
install_copy()
vmf = make_map()
root = os.path.dirname(vmf) + '/content'
shutil.rmtree(W + '/out', ignore_errors=True)
# a killed earlier run leaves an autosave whose «Несохранённая работа» window would cover the editor
shutil.rmtree(W + '/autosave', ignore_errors=True)

# an addon folder as a modder hands it over
ADD = FILES + '/addon'
shutil.rmtree(ADD, ignore_errors=True)
SRC = 'models/props_borealis/mooring_cleat01'
cleat = model_copy(SRC, ADD + '/models/rhkit', 'cleat', 'rhkit/cleat.mdl', 'models\\rhkit/')
os.makedirs(ADD + '/materials/models/rhkit', exist_ok=True)
vmt_text = hl2_file('materials/models/props_borealis/mooring_cleat001.vmt').decode('latin1').replace('props_borealis', 'rhkit')
open(ADD + '/materials/models/rhkit/mooring_cleat001.vmt', 'w', encoding='latin1').write(vmt_text)
open(ADD + '/materials/models/rhkit/mooring_cleat001.vtf', 'wb').write(hl2_file('materials/models/props_borealis/mooring_cleat001.vtf'))
# only the .mdl of a second model
BRK = FILES + '/broken'
shutil.rmtree(BRK, ignore_errors=True)
model_copy(SRC, BRK, 'broken', 'rhkit/broken.mdl', 'models\\rhkit/', parts=('mdl',))
# a whole model whose material is nowhere
NOM = FILES + '/nomat'
shutil.rmtree(NOM, ignore_errors=True)
nomat = model_copy(SRC, NOM, 'nomat', 'rhkit/nomat.mdl', 'models\\rhnone/')
bell = wav(FILES + '/Колокол.wav', 22050)
bad = wav(FILES + '/gong48.wav', 48000)
CLEAT = 'models/rhkit/cleat.mdl'


def wait(pred, what, timeout=30):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.2)
    raise RuntimeError(f'timed out: {what}')


def refused_for(st, name):
    return [r for r in (st['last'] or {}).get('refused', []) if name in r[0]]


ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ok, st = ed.try_call(cmd='assets', op='state')
    check(ok, 'assets command answers')
    if not ok:
        finish()
    ed.click('seg:Ресурсы', frames=6)

    ed.drop(cleat['mdl'], BRK + '/broken.mdl', nomat['mdl'], bell, bad)
    st = wait(lambda: (lambda s: s if s['last'] else None)(ed.assets(op='state')), 'import done')
    added = set(st['last']['added'])
    want = {CLEAT, 'models/rhkit/cleat.vvd', 'models/rhkit/cleat.dx90.vtx', 'models/rhkit/cleat.phy',
            'materials/models/rhkit/mooring_cleat001.vmt', 'materials/models/rhkit/mooring_cleat001.vtf', 'sound/rh_rhtest/kolokol.wav'}
    check(want <= added, f'model with its parts and material, and the sound, came in: {sorted(added)}')
    check(all(os.path.isfile(f'{root}/{r}') for r in want), 'files lie in the project folder by their game paths')
    rb = refused_for(st, 'broken.mdl')
    check(rb and 'broken.vvd' in rb[0][1] and 'dx90.vtx' in rb[0][1], f'model without parts refused, parts named: {rb}')
    rn = refused_for(st, 'nomat.mdl')
    check(rn and 'models/rhnone/mooring_cleat001' in rn[0][1], f'model without material refused, material named: {rn}')
    rg = refused_for(st, 'gong48.wav')
    check(rg and '48000' in rg[0][1], f'48 kHz sound refused with the reason: {rg}')
    check(not os.path.exists(f'{root}/models/rhkit/broken.mdl') and not os.path.exists(f'{root}/models/rhkit/nomat.mdl'), 'refused files were not copied')
    ed.settle(10)
    ed.shot('1_imported')
    if ed.rect('res:refused_ok'):
        ed.click('res:refused_ok')

    # put the model on the floor from its tile
    ed.click('res:filter:model', frames=4)
    ed.click(f'res:{CLEAT}', frames=4)
    ed.call(cmd='camera', pos=[60, 256, 200], ang=[35, 0])
    ed.settle(4)
    v = ed.view()
    ed.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, frames=4)
    ed.settle(6)
    ed.shot('2_placing')
    ed.inp({'click': 'left'}, frames=6)
    ed.key('Escape', frames=4)
    props = ed.call(cmd='list', model=CLEAT)
    items = props['entities']
    check(len(items) == 1, f'one model stands on the map: {str(props)[:200]}')
    check(items and items[0].get('class') == 'prop_static', f'it is a prop_static: {items[0].get("class") if items else None}')
    st = wait(lambda: (lambda s: s if any(e['rel'] == CLEAT and e['used'] for e in s['entries']) else None)(ed.assets(op='state')), 'usage seen', 10)
    pack = set(st['pack'])
    check({CLEAT, 'models/rhkit/cleat.vvd', 'models/rhkit/cleat.dx90.vtx', 'materials/models/rhkit/mooring_cleat001.vtf'} <= pack, f'the build will carry the model and its material: {sorted(pack)}')
    check('sound/rh_rhtest/kolokol.wav' not in pack, 'the unused sound is not packed')
    if not ed.rect('res:filter:'):
        ed.click('seg:Вещи', frames=4)
        ed.click('seg:Ресурсы', frames=4)
    ed.click('res:filter:', frames=4)
    ed.settle(10)
    ed.shot('3_placed')

    # an unused sound goes away through its menu; the used model cannot
    ed.click('res:sound/rh_rhtest/kolokol.wav', button='right', frames=6)
    ed.shot('4_menu')
    ed.click('res:menu:remove', frames=6)
    check(not os.path.exists(f'{root}/sound/rh_rhtest/kolokol.wav'), 'unused sound removed from the folder')
    ok, why = ed.try_call(cmd='assets', op='remove', rel=CLEAT)
    check(not ok and os.path.isfile(f'{root}/{CLEAT}'), f'a model on the map is not removed: {why}')

    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.click(tiles[0], frames=6) if tiles else ed.key('F9', frames=6)
    ed.wait_rect('build:go')
    ed.settle(4)
    ed.shot('5_build_dialog')
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    t0 = time.time()
    while time.time() - t0 < 900:
        s = ed.call(cmd='compile', op='status').get('job') or {}
        if s.get('exit') is not None or s.get('error'):
            break
        time.sleep(2)
    check(s.get('exit') == 0, f'build finished: exit {s.get("exit")} {s.get("error")}')
    ed.settle(6)
    ed.shot('6_built')
    bsp = W + '/out/rhtest/rhtest.bsp'
    if os.path.isfile(bsp):
        sp = bsp_static_props(bsp)
        check(sp == [CLEAT], f'static prop lump holds the model: {sp}')
        pak = bsp_pak_names(bsp)
        for r in (CLEAT, 'models/rhkit/cleat.vvd', 'models/rhkit/cleat.dx90.vtx', 'models/rhkit/cleat.phy',
                  'materials/models/rhkit/mooring_cleat001.vmt', 'materials/models/rhkit/mooring_cleat001.vtf'):
            check(pak.get(r) == open(f'{root}/{r}', 'rb').read(), f'pak carries {r}')
    else:
        check(False, 'no BSP')
finally:
    ed.stop()

# a map naming files nobody has
miss = ('entity\n{\n\t"id" "200"\n\t"classname" "prop_static"\n\t"model" "models/rhkit/gone.mdl"\n\t"origin" "128 128 0"\n\t"angles" "0 0 0"\n}\n'
        'entity\n{\n\t"id" "201"\n\t"classname" "ambient_generic"\n\t"message" "rh_rhtest/vanished.wav"\n\t"origin" "128 128 64"\n}\n')
vmf2 = make_map('rhmiss', miss)
ed = Ed(tag + 'm', args=[vmf2], scale=scale)
try:
    ed.wait_loaded()
    ed.click('seg:Ресурсы', frames=6)
    st = wait(lambda: (lambda s: s if s['missing'] else None)(ed.assets(op='state')), 'missing seen', 15)
    names = {m['name'] for m in st['missing']}
    check('models/rhkit/gone.mdl' in names, f'missing model reported: {names}')
    gone = [m for m in st['missing'] if m['name'] == 'models/rhkit/gone.mdl']
    check(gone and gone[0]['ids'] == [200], f'with what uses it: {gone}')
    ed.click('res:filter:missing', frames=6)
    ed.settle(6)
    ed.shot('7_missing')
    ed.click('res:missing:0', frames=6)
    ents = ed.call(cmd='list', model='models/rhkit/gone.mdl')['entities']
    check(ents and ents[0]['id'] == 200 and ents[0]['selected'], f'«Выбрать» selects what uses it: {ents}')
    ed.settle(8)
    ed.shot('8_missing_selected')
finally:
    ed.stop()
finish()
