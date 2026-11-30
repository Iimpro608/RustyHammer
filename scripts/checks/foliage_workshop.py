"""Built-in «Растения» sets never take models of installed addons or workshop packages, even when the install
has workshop trees; a workshop model gets into the brush only by a click in the catalogue, and the card then
says «в наборе есть модели из мастерской (N)».
Usage: foliage_workshop.py [scale]. Shares the sandbox of foliage_newmap.py (scratchpad/sbfol), whose game
folder is this install's, so the catalogue holds its addons."""
import json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from nmlib import Ed, check, finish

SB = nmlib.SB
nmlib.W = SB + '/sbfol'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wffol.exe'
built = os.environ.get('WF_EXE', SB + '/lighttarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'fws{int(scale * 10)}'
W = nmlib.W
shutil.rmtree(nmlib.MAPS, ignore_errors=True)
nmlib.install_copy(built)
os.makedirs(W, exist_ok=True)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)


def st():
    return ed.call(cmd='status')


def wait(cond, limit=60, step=0.5):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = cond()
        if v:
            return v
        time.sleep(step)
    return None


def low(p):
    return p.replace('\\', '/').lower()


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click('newmap:time:night')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    ed.key('Escape')
    wait(lambda: (st().get('catalog') or {}).get('ready'), 900, 2)
    time.sleep(3)

    shop = ed.call(cmd='catalog', pack='addons', show_hidden=True, limit=50000)
    shop_models = {low(i['model']) for i in shop['items'] if i['pack'].startswith('Аддон')}
    trees = [i for i in shop['items'] if i['pack'].startswith('Аддон') and i['cat'] == 'tree' and not i['hidden_by_default']]
    check(len(trees) > 0, f'the sandbox has workshop trees to tempt the sets: {len(trees)} of {len(shop_models)} addon models')

    presets = st()['foliage']['presets']
    bad = {p['key']: [m for m in p['models'] if low(m) in shop_models] for p in presets}
    bad = {k: v for k, v in bad.items() if v}
    for p in presets:
        print(f"  {p['key']:7} {p['from']:50} {[m.rsplit('/', 1)[-1] for m in p['models']]}")
    check(all(p['models'] for p in presets) and not bad, f'every built-in set is filled without workshop models: {bad}')
    check(not any(p['from'].startswith('из каталога: «Аддон') for p in presets), 'no set says it comes from an addon')

    if not ed.rect('tool:Растения'):
        ed.click('group:things', frames=6)
    ed.click('tool:Растения', frames=6)
    ed.click('foliage:preset:forest', frames=4)
    b = st()['foliage']['brush']
    check(b['workshop'] == 0 and not ed.rect('foliage:workshop'), f'«Лес» brings no workshop model and no note: {b["workshop"]}')

    tree = trees[0]['model']
    name = tree.replace('\\', '/').rsplit('/', 1)[-1].rsplit('.', 1)[0]
    ed.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'text': name}, frames=6)
    time.sleep(2)
    ed.settle(6)
    n0 = len(b['models'])
    # a tall card pushes the list down: click the top of the first thumbnail, scrolling the panel if needed
    bottom = ed.ui()['view_rect'][3]
    r = ed.rect('model:0')
    for _ in range(12):
        if r and r[1] + 30 < bottom:
            break
        ed.inp({'move': [r[0] + 10, bottom - 60]}, {'wait': 2}, {'wheel': -3}, {'wait': 4}, frames=6)
        r = ed.rect('model:0')
    print(f'  first thumbnail {r}, view bottom {bottom}')
    ed.click_at((r[0] + r[2]) / 2, r[1] + 20, frames=10)
    b = st()['foliage']['brush']
    added = [m for m in b['models'] if low(m) in shop_models]
    check(len(b['models']) == n0 + 1 and added, f'a click on the workshop tree «{name}» adds it to the brush: {added}')
    check(b['workshop'] == len(added), f'the brush counts its workshop models: {b["workshop"]}')
    note = wait(lambda: ed.rect('foliage:workshop'), 5, 0.3)
    card = ed.rect('foliage:card')
    check(bool(note) and card and note[1] >= card[1] and note[3] <= card[3] + 1, f'the card shows «в наборе есть модели из мастерской ({len(added)})» inside its visible box: {note} in {card}')
    print(ed.shot('workshop_note'))
finally:
    ed.stop()
finish()
