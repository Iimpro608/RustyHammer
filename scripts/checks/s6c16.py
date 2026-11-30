"""Stage 6c, the card of a drawn block in plain words and a hollow that shows, through real input on a new map:
in «Простой» the card of the selected result says «Блок» and «деталь» (the class only in «Полный»), and the
material by its Russian name, so does the label under the pointer; «Сделать полым» draws the emptiness through the walls for a moment and the
card says the inside is empty. Low side shots during the flash.
usage: s6c16.py [scale]"""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from sb8lib import check, FAILS

SB = nmlib.SB
SBH = os.environ.get('SBH_DIR') or SB + '/sbhut'
nmlib.W, nmlib.SHOTS, nmlib.MAPS, nmlib.EXE = SBH, SBH + '/shots', SBH + '/maps', SBH + '/bin/wfhut.exe'
BUILT = os.environ.get('SBH_EXE') or SB + '/rusttarget/release/rusty-hammer.exe'
scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'card{int(scale * 10)}'
for d in ('maps', 'lad', 'out', 'edit', 'autosave'):
    nmlib.shutil.rmtree(f'{SBH}/{d}', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{SBH}/{f}'):
        os.remove(f'{SBH}/{f}')
nmlib.install_copy(BUILT)


def px(e, *pts):
    return e.call(cmd='house', op='screen', pts=[list(p) for p in pts])['px']


def click_when(e, name, wait=20, **kw):
    t0 = time.time()
    while e.rect(name) is None and time.time() - t0 < wait:
        e.settle(3)
    e.click(name, **kw)


def card(e):
    return e.ui().get('brush_card') or {}


e = nmlib.Ed(tag, scale=scale)
try:
    e.settle(10)
    click_when(e, 'start:new', frames=6)
    click_when(e, 'newmap:name')
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Карточка'}, frames=4)
    click_when(e, 'newmap:ground:grass')
    e.click('newmap:time:day')
    e.click('newmap:create', frames=6)
    e.wait_loaded()
    t0 = time.time()
    while time.time() - t0 < 8:
        if e.ui().get('tour') is not None:
            e.key('Escape', frames=6)
            break
        e.settle(3)
    e.call(cmd='camera', pos=[0, -700, 600], ang=[40, 90])
    e.settle(8)
    e.call(cmd='tool', name='block')
    e.settle(6)
    a, b = px(e, (-128, -128, 0), (128, 128, 0))
    e.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 14}}, {'wait': 4}, {'release': 'left'}, frames=12)
    e.settle(6)
    i = e.call(cmd='brush', op='info')
    check(len(i.get('ids') or []) == 1, f'a block drawn: {i.get("ids")}')
    e.call(cmd='tool', name='select')
    e.settle(8)
    c = card(e)
    check(c.get('title') == 'Блок' and c.get('kinds') == ['деталь'], f'«Простой»: the card says «Блок», «деталь»: {c}')
    m = px(e, (0, 0, 64))[0]
    e.inp({'move': m}, {'wait': 6}, frames=6)
    e.settle(6)
    s = (e.ui().get('surface') or {}).get('text')
    check(s == 'Блок · камень', f'the label under the pointer names the material plainly: {s}')
    print(e.shot('card_simple'))

    # the class name is for «Полный»
    r = e.rect('mode')
    e.inp({'move': [r[0] + (r[2] - r[0]) * 0.75, (r[1] + r[3]) / 2]}, {'wait': 3}, {'click': 'left'}, frames=10)
    e.settle(8)
    c = card(e)
    check(c.get('title') == 'Блок' and c.get('kinds') == ['func_detail'], f'«Полный»: «Блок», func_detail: {c}')
    print(e.shot('card_full'))
    e.inp({'move': [r[0] + (r[2] - r[0]) * 0.25, (r[1] + r[3]) / 2]}, {'wait': 3}, {'click': 'left'}, frames=10)
    e.settle(8)
    check(card(e).get('title') == 'Блок', f'back in «Простой»: {card(e)}')

    # «Сделать полым» shows the emptiness through the walls, then the card says so
    e.call(cmd='camera', pos=[0, -520, 60], ang=[3, 90])
    e.settle(8)
    e.click('brush:hollow', frames=4)
    e.settle(2)
    i = e.call(cmd='brush', op='info')
    check(len(i.get('ids') or []) == 6 and i.get('hollow_flash') == 1, f'hollow: six walls, the inside drawn: {len(i.get("ids") or [])}, flash {i.get("hollow_flash")}')
    print(e.shot('hollow_flash'))
    check(card(e).get('hollowed') == 16 and e.rect('brush:hollowed') is not None, f'the card says the inside is empty: {card(e)}')
    t0 = time.time()
    while time.time() - t0 < 8 and e.call(cmd='brush', op='info').get('hollow_flash'):
        time.sleep(0.3)
    check(not e.call(cmd='brush', op='info').get('hollow_flash'), 'the flash goes out by itself')
    e.settle(4)
    print(e.shot('hollow_after'))
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
