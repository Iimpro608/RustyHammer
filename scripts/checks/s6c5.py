"""Stage 6c, the card's «Форма»: «Сделать полым» with walls too thick is refused with the reason; at 16 units
the block becomes six walls in one undo step; «В мир» and «В сущность» move the walls between the world and a
new func_detail, each one undo step; the saved file has them in one entity and an area build compiles."""
import os, re, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

CAM = dict(pos=[-8150, 10900, 1250], ang=[35, 90])
LO, HI = [-8400, 11440, 649], [-8208, 11632, 777]


def info(e):
    return e.call(cmd='brush', op='info')


def hist(e):
    return e.call(cmd='history').get('undo') or []


def set_thickness(e, v):
    e.click('brush:hollow_t', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': str(v)}, {'key': 'Enter'}, frames=6)


def say(e):
    return str(e.ui().get('toast') or '') + ' ' + str(e.ui().get('status_msg') or '')


e = Ed('s6c5')
try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    e.full()
    e.call(cmd='camera', **CAM)
    sid = e.call(cmd='brush', op='box', lo=LO, hi=HI)['created']
    e.call(cmd='tool', name='select')
    e.call(cmd='brush', op='select', brush=sid)
    e.settle(10)
    check(e.rect('brush:hollow') is not None and e.rect('brush:hollow_t') is not None, 'the card has «Сделать полым» and its thickness')

    # too thick: the block has nothing left inside
    h0 = len(hist(e))
    set_thickness(e, 100)
    e.click('brush:hollow', frames=8)
    e.settle(4)
    m = say(e)
    print('thick:', m)
    check(len(hist(e)) == h0 and info(e).get('ids') == [sid], 'walls of 100 in a 128 high block are refused, nothing changes')
    check('заполнят браш' in m, f'and says why: {m}')

    set_thickness(e, 16)
    e.click('brush:hollow', frames=8)
    e.settle(6)
    i = info(e)
    walls = i.get('ids') or []
    h = hist(e)
    print('hollow:', walls, h[-1:], i.get('bounds'))
    check(len(walls) == 6 and sid in walls, f'six walls, the block itself among them: {walls}')
    check(len(h) == h0 + 1 and h[-1].get('label') == 'Сделать полым', f'one undo step «Сделать полым»: {h[-1:]}')
    lo, hi = i.get('bounds')
    check([round(x) for x in lo] == LO and [round(x) for x in hi] == HI, f'the walls fill the outline of the block: {lo} {hi}')
    thin = 0
    for w in walls:
        cs = e.call(cmd='brush', op='corners', brush=w)['corners']
        size = sorted(max(c[k] for c in cs) - min(c[k] for c in cs) for k in range(3))
        thin += abs(size[0] - 16) < 0.01
    check(thin == 6, f'every wall is 16 thick: {thin}')
    print(e.shot('hollow'))

    # world and back into an entity
    e.click('brush:to_world', frames=8)
    e.settle(6)
    i = info(e)
    h = hist(e)
    print('to world:', i.get('owners'), h[-1:])
    check(i.get('owners') == 'мир ×6' and h[-1].get('label') == 'Браши в мир' and len(i.get('ids') or []) == 6, f'«В мир»: {i.get("owners")} {h[-1:]}')
    e.click('brush:tie', frames=8)
    e.settle(6)
    i = info(e)
    h = hist(e)
    tied = i.get('ids') or []
    print('tie:', i.get('owners'), h[-1:])
    check(i.get('owners') == 'func_detail ×6' and h[-1].get('label') == 'Браши в func_detail' and len(tied) == 6, f'«В сущность»: {i.get("owners")} {h[-1:]}')
    check(len(hist(e)) == h0 + 3, 'each move one undo step')

    v = e.ui()['view_rect']
    mid = [(v[0] + v[2]) / 2, v[1] + 20]
    e.inp({'move': mid}, {'key_down': 'Control'}, {'key': 'z'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    back = [w for w in tied if e.try_call(cmd='brush', op='corners', brush=w)[0]]
    check(not back, f'undo takes the walls out of the entity again: {back}')
    e.inp({'key_down': 'Control'}, {'key': 'y'}, {'key_up': 'Control'}, frames=10)
    e.settle(6)
    check(all(e.try_call(cmd='brush', op='corners', brush=w)[0] for w in tied), 'redo puts them back in')

    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(60):
        if not e.call(cmd='status').get('unsaved'):
            break
        time.sleep(1)
    check(not e.call(cmd='status').get('unsaved'), 'saved')
    vmf = open(W + '/edit/rp_widowsfield_a1.vmf', encoding='utf-8', errors='replace').read()
    holder = [b for b in re.split(r'\n(?=entity\s*\n)', vmf) if all(f'"id" "{w}"' in b for w in tied)]
    check(len(holder) == 1 and '"classname" "func_detail"' in holder[0], f'one func_detail entity holds the six walls in the saved file: {len(holder)}')
    check(f'"id" "{sid}"' not in vmf.split('\nentity')[0], 'the old block is gone from the world part')

    e.call(cmd='brush', op='clear')
    e.call(cmd='camera', **CAM)
    e.key('F9', frames=8)
    for _ in range(60):
        if (e.call(cmd='compile', op='status').get('plan') or {}).get('area'):
            break
        time.sleep(1)
    e.click('build:mode:area')
    e.settle(4)
    ok = False
    for _ in range(2):
        e.click('build:go', frames=8)
        t0 = time.time()
        while time.time() - t0 < 15:
            j = e.call(cmd='compile', op='status').get('job') or {}
            if j.get('mode') == 'area' and j.get('running'):
                ok = True
                break
            time.sleep(0.5)
        if ok:
            break
    t0 = time.time()
    j = {}
    while time.time() - t0 < 900:
        j = e.call(cmd='compile', op='status').get('job') or {}
        if not j.get('running'):
            break
        time.sleep(1)
    check(ok and j.get('exit') == 0, f'area build: exit={j.get("exit")} error={j.get("error")}')
    log = open(W + '/out/area/vbsp.log', encoding='utf-8', errors='replace').read() if os.path.exists(W + '/out/area/vbsp.log') else ''
    bad = [l for l in log.splitlines() if re.search(r'leaked|brush.*(invalid|degenerate)|bad brush|mixed face', l, re.I)]
    check(log and not bad, f'vbsp quiet about the walls: {bad[:3]}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
