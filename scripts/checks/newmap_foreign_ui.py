"""A Hammer-made map through real input: the «Неизвестное, сохранено как есть» note with its list and «Понятно», and
the map's visgroups as switches in «Слои» (a parent off hides its children; one child back on brings the parent
on with the other children still off). Switching groups changes nothing in the file: saved under a new name it
is the original byte for byte. Needs the copies made by newmap_foreign.py.
Usage: newmap_foreign_ui.py [scale]. Exits nonzero on any failure."""
import os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'nmfu{int(scale * 10)}'
SRC = W + '/foreign/rp_duskfall/rp_duskfall.vmf'
if not os.path.exists(SRC):
    print('run newmap_foreign.py first')
    sys.exit(2)
D = W + f'/foreign_ui{int(scale * 10)}'
shutil.rmtree(D, ignore_errors=True)
os.makedirs(D)
MAP = D + '/rp_duskfall.vmf'
shutil.copyfile(SRC, MAP)
# A real unsupported section keeps the note and its buttons under test on maps with editable pictures.
with open(MAP, 'ab') as fixture:
    fixture.write(b'\nforeign_test\n{\n\t"keep" "yes"\n}\n')
RAW = open(MAP, 'rb').read()
install_copy()


def groups(e):
    return {g['id']: g for g in e.call(cmd='visgroups')['groups']}


def open_layers(e):
    if not e.rect('visgroup:9300'):
        e.click('menu:Слои', frames=8)
    e.wait_rect('visgroup:9300')


e = Ed(tag, scale=scale)
try:
    e.settle(10)
    t0 = time.time()
    e.call(cmd='app', op='open', path=MAP, force=True)
    e.wait_loaded(600)
    print(f'opened in {time.time() - t0:.1f} s')
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.settle(6)

    # the note
    e.wait_rect('foreign:note')
    fo = e.call(cmd='foreign')
    keys = {i['key']: i['count'] for i in fo['items']}
    print('note:', keys, f'scan {fo["scan_ms"]} ms')
    pics = e.call(cmd='decal', op='info')
    check(len(pics['overlays']) == 173 and len(pics['decals']) == 45, 'all pictures available to the decal tool')
    check(keys == {'block:foreign_test': 1}, f'only the extra section needs the note: {keys}')
    check(not any(k.startswith('class:') for k in keys), 'entities the editor shows are not listed')
    e.click('foreign:more', frames=6)
    print(e.shot('note_more'))
    e.click('foreign:ok', frames=6)
    check(e.rect('foreign:note') is None and not e.call(cmd='foreign')['note'], '«Понятно» closes the note')

    # visgroups
    g = groups(e)
    check(len(g) == 86, f'86 Hammer groups: {len(g)}')
    top = g[9300]
    check(top['depth'] == 0 and g[9201]['parent'] == 9300, 'nesting kept')
    open_layers(e)
    print(e.shot('layers'))
    t0 = time.time()
    e.click('visgroup:9300', frames=10)
    vg = e.call(cmd='visgroups')
    print(f'parent off in {time.time() - t0:.1f} s:', vg['hidden_entities'], 'entities,', vg['hidden_brushes'], 'brushes')
    g = groups(e)
    check(g[9300]['off'], 'parent off')
    check(vg['hidden_entities'] + vg['hidden_brushes'] == top['entities'] + top['brushes'] > 0, f'all it holds hidden: {vg["hidden_entities"]}+{vg["hidden_brushes"]} of {top["entities"]}+{top["brushes"]}')
    open_layers(e)
    print(e.shot('parent_off'))
    e.click('visgroup:9201', frames=10)
    g = groups(e)
    check(not g[9300]['off'] and not g[9201]['off'] and g[9202]['off'], f'child on: parent on, sibling off: {g[9300]["off"]} {g[9201]["off"]} {g[9202]["off"]}')
    vg = e.call(cmd='visgroups')
    check(0 < vg['hidden_entities'] + vg['hidden_brushes'] < top['entities'] + top['brushes'], f'part hidden: {vg["hidden_entities"]}+{vg["hidden_brushes"]}')
    open_layers(e)
    print(e.shot('child_on'))
    check(not e.call(cmd='status')['unsaved'], 'switching groups is not an edit')
    out = D + '/saved.vmf'
    e.call(cmd='save_as', path=out)
    check(open(out, 'rb').read() == RAW, 'saved with groups off: the original byte for byte')
    e.key('Escape', frames=4)
    e.call(cmd='visgroups', op='all')
    vg = e.call(cmd='visgroups')
    check(vg['hidden_entities'] + vg['hidden_brushes'] == 0, 'all back on')
finally:
    e.stop()
finish()
