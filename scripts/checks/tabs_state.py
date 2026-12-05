"""What a map holds besides blocks and things comes back with its tab: on map A (a new map with its ground)
unsaved ground added beside the old and a tier above it, a model's part given another material and another sky;
a switch to B and back brings all of it, each undoes, and after a save A opened again from its file has them.
usage: tabs_state.py [scale] [simple]"""
import os, re, shutil, sys, time
from hlib import *

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
simple = 'simple' in sys.argv[2:]
tag = 'tabst_' + scale.replace('.', '') + ('_s' if simple else '')
B = f'{W}/maps/{tag}_b.vmf'
TABS = W + '/tabs'
MODELS = ['models/props_junk/wood_crate001a.mdl', 'models/props_c17/oildrum001.mdl', 'models/props_lab/mobileprojector.mdl',
          'models/props_combine/combine_interface001.mdl', 'models/props_phx/misc/soccerball.mdl']
MATS = ['brick/brickwall001a', 'brick/brickwall003a', 'concrete/concretefloor001a', 'metal/metalfloor001a', 'wood/woodwall009a']
install_copy()
shutil.rmtree(TABS, ignore_errors=True)
if simple and os.path.exists(W + '/settings.json'):
    os.remove(W + '/settings.json')
shutil.copy2(TESTMAP, B)

ed = None


def same(a, b):
    return bool(a) and bool(b) and os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


def on_screen(path, timeout=180):
    t0 = time.time()
    while time.time() - t0 < timeout:
        ok, s = ed.try_call(cmd='status')
        if ok and s.get('loaded') and same(s.get('file'), path):
            ed.settle(6)
            return s
        time.sleep(0.3)
    raise RuntimeError(f'{path} did not come on screen')


def save():
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=4)
    t0 = time.time()
    while time.time() - t0 < 60:
        s = ed.call(cmd='status')
        if not s['busy'] and not s['unsaved']:
            return s
        time.sleep(0.2)
    raise RuntimeError('save did not finish')


def undo(redo=False):
    if redo:
        ed.inp({'key_down': 'Control'}, {'key_down': 'Shift'}, {'key': 'z'}, {'key_up': 'Shift'}, {'key_up': 'Control'}, frames=10)
    else:
        ed.inp({'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    ed.settle(6)


def ent(i):
    return next((x for x in ed.call(cmd='list', query=str(i), limit=5)['entities'] if x['id'] == i), {})


def ground_count():
    ed.call(cmd='ground_sel', op='select', all=True)
    n = ed.call(cmd='ground_sel', op='info').get('count') or 0
    ed.call(cmd='ground_sel', op='clear')
    return n


def sky():
    return (ed.call(cmd='world', op='info') or {}).get('sky')


def ground_box():
    """Where the ground lies, not only how many pieces: a tier back in the wrong place or height shows here."""
    ed.call(cmd='ground_sel', op='select', all=True)
    i = ed.call(cmd='ground_sel', op='info')
    ed.call(cmd='ground_sel', op='clear')
    return [round(v) for v in (i.get('lo') or []) + (i.get('hi') or [])], i.get('tiers')


def state(pid):
    x = ent(pid)
    return {'ground': ground_count(), 'box': ground_box(), 'mats': sorted((m['index'], m['material']) for m in (x.get('mats') or [])), 'sky': sky()}


try:
    ed = Ed(tag, {'WF_SCALE': scale, 'WF_MAPS_DIR': W + '/maps', 'WF_WINDOW': '1280x800'}, args=(B,))
    ed.wait_loaded()
    on_screen(B)

    # A: a new map with its ground, a model on it, saved
    ed.call(cmd='new_map', name=f'{tag}_a', size='small', ground='grass', time='day', dir=W + '/maps', force=True)
    t0 = time.time()
    A = None
    while time.time() - t0 < 180 and not A:
        ok, s = ed.try_call(cmd='status')
        if ok and s.get('loaded') and not same(s.get('file'), B):
            A = s.get('file')
        time.sleep(0.3)
    check(bool(A), f'map A is made and open ({A})')
    ed.settle(10)
    pid = None
    for m in MODELS:
        ok, r = ed.try_call(cmd='place', model=m, pos=[0, 0, 0])
        if ok:
            pid = (r.get('entities') or [{}])[0].get('id') or r.get('id')
            if pid:
                break
    check(bool(pid), f'a model stands on A ({pid})')
    save()
    text0 = open(A, encoding='utf-8', errors='replace').read()

    # unsaved on A: a part's material, the sky, ground added beside the old
    mat = None
    for k in range(3):
        for m in MATS:
            ok, _ = ed.try_call(cmd='slot', ids=[pid], index=k, material=m)
            if ok:
                mat = (k, m)
                break
        if mat:
            break
    check(bool(mat), f'a part of the model takes another material ({mat})')
    old_sky = sky()
    skies = [s if isinstance(s, str) else s.get('sky') for s in (ed.call(cmd='world', op='skies') or [])]
    new_sky = next((s for s in skies if s and s != old_sky), None)
    if new_sky:
        ed.call(cmd='world', op='sky', sky=new_sky)
    g0 = ground_count()
    ed.call(cmd='ground_sel', op='select', all=True)
    ok, r = ed.try_call(cmd='ground_sel', op='add', place='east', size=[1024, 1024], rise=0)
    ed.call(cmd='ground_sel', op='clear')
    ed.settle(10)
    g1 = ground_count()
    # a tier: ground above the old, over part of it
    ed.call(cmd='ground_sel', op='select', all=True)
    ok_t, rt = ed.try_call(cmd='ground_sel', op='add', place='above', size=[512, 512])
    ed.call(cmd='ground_sel', op='clear')
    ed.settle(10)
    sa = ed.call(cmd='status')
    st_a = state(pid)
    print('   A before:', st_a, 'undo', sa['undo'], 'ground was', g0, flush=True)
    check(ok and g1 > g0, f'ground added beside the old ({g0} → {g1}; {r if not ok else ""})')
    check(ok_t and st_a['ground'] > g1, f'a tier added above the ground ({g1} → {st_a["ground"]}; {rt if not ok_t else ""})')
    check(new_sky is not None and st_a['sky'] == new_sky, f'A has another sky ({old_sky} → {st_a["sky"]})')
    check(sa['unsaved'] and sa['undo'] >= 4, f'A has its unsaved steps ({sa["undo"]})')
    ed.shot('a_before')

    # «Добавить землю» left open on A with a material picked by hand
    own = None
    for m in ('nature/grassfloor002a', 'nature/dirtfloor003a', 'nature/blendgrassgravel001a', 'nature/rockfloor005a'):
        ok, _ = ed.try_call(cmd='ground_sel', op='add_own', material=m)
        if ok:
            own = m
            break
    adding = ed.call(cmd='ground_sel', op='info').get('adding') or {}
    check(own is not None and adding.get('own') == own and adding.get('open'), f'«Добавить землю» is open on A with its own material ({adding.get("own")})')

    # to B and back
    ed.call(cmd='tabs', op='switch', path=B)
    on_screen(B)
    check(not ed.call(cmd='status').get('unsaved'), 'B is on screen, clean')
    adding = ed.call(cmd='ground_sel', op='info').get('adding') or {}
    check(not adding.get('open') and adding.get('own') is None, f'on B «Добавить землю» is closed and A\'s material is not carried over ({adding})')
    ed.call(cmd='tabs', op='switch', path=A)
    s = on_screen(A)
    back = state(pid)
    print('   A back:', back, 'undo', s['undo'], flush=True)
    check(back == st_a, f'ground and tier, the part\'s material and the sky came back with A ({back})')
    check(s['unsaved'] and s['undo'] == sa['undo'], f'A came back unsaved with its undo list ({s["undo"]}, was {sa["undo"]})')
    ed.shot('a_back')

    # each step undoes and comes again
    undo()
    u0 = state(pid)
    check(u0['ground'] == g1, f'undo takes the tier away ({u0["ground"]}, beside-ground count {g1})')
    undo()
    u1 = state(pid)
    check(u1['ground'] == g0 and u1['sky'] == new_sky and u1['mats'] == st_a['mats'], f'undo takes the added ground away ({u1})')
    undo()
    u2 = state(pid)
    check(u2['sky'] == old_sky and u2['mats'] == st_a['mats'], f'undo puts the old sky back ({u2["sky"]})')
    undo()
    u3 = state(pid)
    check(not u3['mats'], f'undo takes the part\'s material away ({u3["mats"]})')
    for _ in range(4):
        undo(redo=True)
    r3 = state(pid)
    check(r3 == st_a, f'redo brings all of it again ({r3})')

    # save, close the tab, open A again from its file
    save()
    text1 = open(A, encoding='utf-8', errors='replace').read()
    check(text1 != text0 and f'"skyname" "{new_sky}"' in text1 and '"rh_mat' in text1, 'the saved file has the new sky and the swap')
    ed.call(cmd='tabs', op='switch', path=B)
    on_screen(B)
    ed.call(cmd='tabs', op='close', path=A)
    ed.settle(4)
    check(not any(same(t['path'], A) for t in ed.call(cmd='tabs', op='state')['tabs']), 'A\'s tab is closed')
    ed.call(cmd='app', op='dialog_result', kind='open', path=A)
    on_screen(A)
    again = state(pid)
    check(again == st_a, f'A opened again from its file has all of it ({again})')
    ed.shot('a_reopened')
except Exception as e:
    check(False, f'run broke: {e!r}')
finally:
    if ed:
        ed.stop()
print('FAILED:' if FAILS else 'ALL OK', len(FAILS))
sys.exit(1 if FAILS else 0)
