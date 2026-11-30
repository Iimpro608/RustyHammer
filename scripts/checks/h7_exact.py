"""Exact numbers in «Править» («Полный» mode): a wall's ends are fields on the card; a value typed into
one moves that end, the corner joint with the neighbour is redrawn, undo puts it back. In «Простой» the
fields are not there.
usage: h7_exact.py [scale]"""
import shutil, sys, time
sys.path.insert(0, 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse')
from hlib import *
from onground import stands

scale = sys.argv[1] if len(sys.argv) > 1 else '1.0'
tag = 'h7_' + scale.replace('.', '')
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = Ed(tag, {'WF_SCALE': scale}, args=(MAP,))


def info():
    return ed.house(op='info')


def walls():
    return [p for p in info()['parts'] if p['kind'] == 'wall']


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def type_into(mark, value):
    r = ed.rect(mark)
    ed.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=6)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, *[{'text': c} for c in str(value)], {'key': 'Enter'}, frames=10)
    ed.settle(8)


try:
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.house(op='settings', plinth=False)
    ed.house(op='wall', a=[0, 0], b=[256, 0])
    ed.house(op='wall', a=[256, 0], b=[256, 256])
    w0 = next(w for w in walls() if w['a'] == [0, 0] or w['b'] == [0, 0])
    ed.click('seg:Править')
    ed.call(cmd='camera', pos=[128, -500, 300], ang=[25, 90])
    ed.settle(6)

    # 1. «Простой»: no exact fields
    ed.click('seg:Простой')
    ed.house(op='select', ent=w0['ent'])
    ed.settle(4)
    check(ed.rect('build:end:a:x') is None, 'no exact fields in «Простой»')

    # 2. «Полный»: the ends on the card
    ed.click('seg:Полный')
    ed.settle(4)
    c = info()['card']
    check(c['expert'] and c['ends'] is not None, f'«Полный» puts the ends on the card: {c["ends"]}')
    check(ed.rect('build:end:a:x') is not None, 'the fields are there')
    ed.shot('1_fields')
    # the end at the origin goes to x = -40
    k = 'a' if w0['a'] == [0, 0] else 'b'
    type_into(f'build:end:{k}:x', -40)
    w = next((x for x in walls() if x[k] == [-40, 0]), None)
    check(w is not None, f'typing -40 moved that end: {[(x["a"], x["b"]) for x in walls()]}')
    check(len(walls()) == 2, f'still two walls: {len(walls())}')
    # the far end is the joint with the neighbour; moving it along y bends the corner, the neighbour follows
    other = 'b' if k == 'a' else 'a'
    ed.house(op='select', ent=w['ent'])
    ed.settle(4)
    type_into(f'build:end:{other}:y', 16)
    nb = [x for x in walls() if x['ent'] != info()['sel']['ent']]
    ends = [tuple(p) for x in nb for p in (x['a'], x['b'])]
    check((256, 16) in ends, f'the neighbour\'s end followed the joint: {ends}')
    ed.shot('2_moved')
    ctrl('z')
    ctrl('z')
    check(any(x[k] == [0, 0] for x in walls()), f'two undos put it back: {[(x["a"], x["b"]) for x in walls()]}')
    stands(ed, check, 'at the end')
finally:
    ed.stop()
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
