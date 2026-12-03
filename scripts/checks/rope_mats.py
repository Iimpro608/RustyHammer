"""A rope's own material, by real input at scale 1.0 on a map from «Новая карта»:
  1. the rope tool's panel: four kinds and «Свой…»; «Свой…» opens the material window, a pick lights the chip
     with its name; two clicks by the tops of two poles hang a rope in that material, one undo step;
  2. the slack dragged on the card and an end dragged: each one step, the material stays on every node;
  3. the card's «Свой…» gives the rope another material (one step, Ctrl+Z takes it back); a ready kind clears it;
  4. saved, reopened: the same rope with the same material; a save of the reopened map is byte for byte the file;
  5. a draft build: the rope's nodes in the bsp with their material.
usage: rope_mats.py   env WF_EXE"""
import os, sys, time

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
os.environ.setdefault('WF_EXE', SB + '/mattarget/release/rusty-hammer.exe')
sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check, FAILS  # noqa: E402
from mechlib import Run  # noqa: E402

R = Run('sbmat2_rope', 1.0)
ed = R.ed


def ropes():
    return ed.call(cmd='mech', op='ropes')['ropes']


def rope_with(i):
    return next((r for r in ropes() if i in r['ids']), None)


def steps():
    return ed.call(cmd='status').get('undo', 0)


def take_tool():
    if not ed.rect('tool:Игровые'):
        ed.click('group:things', frames=6)
    if not ed.rect('tool:Игровые') and ed.rect('group:more:things'):
        ed.click('group:more:things', frames=6)
    ed.click('tool:Игровые', frames=6)
    ed.click('thing:find', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'верёвка'}, frames=6)
    ed.click('thing:kind:rope', frames=6)


def pick_tile(word, skip=()):
    """Finds `word` in the material window and takes the first tile; its name."""
    R.wait(lambda: ed.rect('mat:search'), 15)
    ed.click('mat:search', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': word}, frames=10)
    ed.settle(12)
    names = sorted(k for k in ed.rects() if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map', 'mat:pack', 'mat:own_picture', 'mat:paste_picture') and not k.startswith('mat:pack:') and k[4:] not in skip)
    if not names:
        return None
    ed.click(names[0], frames=8)
    ed.settle(8)
    return names[0][4:].lower()


def mats_of(r):
    return {R.head(i).get('RopeMaterial') for i in r['ids']}


try:
    R.new_map('Верёвка')
    g = round(max(R.ground_z(x, y) for x in (0, 200, 400) for y in (0, -300)))
    R.new_box([-8, -8, g - 8], [8, 8, g + 192])
    R.new_box([392, -8, g - 8], [408, 8, g + 192])
    R.cam([200, -620, g + 150], [4, 90])

    # 1. the panel's own material
    take_tool()
    check(all(ed.rect(f'rope:kind:{k}') for k in ('rope', 'wire', 'chain', 'cable', 'own')), 'the panel: four kinds and «Свой…»')
    ed.click('rope:kind:own', frames=8)
    MA = pick_tile('cable')
    print('   picked', MA)
    check(bool(MA), f'a material taken in the window: {MA}')
    print(ed.shot('1_panel_own'))
    n0 = steps()
    R.click3((0, -8, g + 188))
    R.click3((400, -8, g + 188))
    rs = ropes()
    r1 = rs[0] if len(rs) == 1 else None
    check(r1 is not None and steps() == n0 + 1, f'two clicks: one rope, one undo step ({len(rs)}, {steps() - n0})')
    V = (MA or '') + '.vmt'
    check(r1 and r1['material'] == V and mats_of(r1) == {V}, f'it is in the own material on every node: {r1 and mats_of(r1)}')
    check(r1 and r1['kind'] is None, f'no ready kind: {r1 and r1["kind"]}')
    print(ed.shot('1_rope'))
    R1 = r1['ids'][0] if r1 else None
    ed.key('Escape')
    ed.key('Escape')

    # 2. rebuilt by the slack and an end
    mid = [200, 0, g + 192 - (r1['sag'][0] if r1 else 77.5)]
    R.click3(mid)
    sr = ed.wait_rect('rope:slack')
    w = sr[2] - sr[0]
    y0 = (sr[1] + sr[3]) / 2
    n0 = steps()
    ed.inp({'move': [sr[0] + w * 0.1, y0]}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [sr[0] + w * 0.5, y0], 'frames': 10}}, {'wait': 4}, {'release': 'left'}, frames=10)
    r = rope_with(R1)
    check(r and r['slack'] != 40 and steps() == n0 + 1, f'the slack dragged: one step ({r and r["slack"]})')
    check(r and mats_of(r) == {V}, f'the slack changed: the material stays ({r and mats_of(r)})')
    top2 = [400, 0, g + 192]
    gz = R.ground_z(330, -160)
    a_, b_ = R.px(top2), R.px((330, -160, gz))
    n0 = steps()
    ed.inp({'move': a_}, {'wait': 3}, {'press': 'left'}, {'drag': {'to': [(a_[0] + b_[0]) / 2, (a_[1] + b_[1]) / 2], 'frames': 8}},
           {'drag': {'to': b_, 'frames': 8}}, {'wait': 3}, {'release': 'left'}, frames=10)
    r = rope_with(R1)
    check(r and steps() == n0 + 1 and mats_of(r) == {V}, f'an end dragged: one step, the material stays ({r and mats_of(r)})')
    print(ed.shot('2_moved'))

    # 3. the card's own chip, then a ready kind
    # the rope stays selected after its end was dragged
    check(ed.rect('rope:kind:own') is not None, 'the card has «Свой…»')
    n0 = steps()
    R.cclick('rope:kind:own', frames=8)
    MB = pick_tile('chain', skip=(MA,))
    r = rope_with(R1)
    VB = (MB or '') + '.vmt'
    check(bool(MB) and r and mats_of(r) == {VB} and steps() == n0 + 1, f'another own one from the card: one step, every node ({MB}, {r and mats_of(r)})')
    print(ed.shot('3_card_own'))
    R.ctrl('z')
    r = rope_with(R1)
    check(r and mats_of(r) == {V}, f'Ctrl+Z: the first own material again ({r and mats_of(r)})')
    R.cclick('rope:kind:wire', frames=8)
    r = rope_with(R1)
    check(r and r['kind'] == 'wire' and mats_of(r) == {'cable/cable.vmt'}, f'«Провод»: the ready kind and its material ({r and (r["kind"], mats_of(r))})')
    R.ctrl('z')
    r = rope_with(R1)
    check(r and mats_of(r) == {V}, f'Ctrl+Z: own again ({r and mats_of(r)})')

    # 4. saved, reopened
    R.save()
    final = open(R.path, 'rb').read()
    R.reopen()
    r = rope_with(R1)
    check(r and r['material'] == V and mats_of(r) == {V}, f'reopened: the rope has its own material ({r and mats_of(r)})')
    ed.call(cmd='save')
    R.wait(lambda: not ed.call(cmd='status').get('unsaved'), 30)
    ed.settle(6)
    check(open(R.path, 'rb').read() == final, 'reopened and saved: byte for byte the file')

    # 5. a draft build
    ents = R.draft()
    got = [e['kv'] for e in ents if e['kv'].get('classname') in ('move_rope', 'keyframe_rope')]
    check(got and all(e.get('RopeMaterial') == V for e in got), f'BSP: the rope nodes with the own material ({[e.get("RopeMaterial") for e in got]})')
finally:
    ed.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
