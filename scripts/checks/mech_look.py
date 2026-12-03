"""The look of a mechanism's blocks, by real input at scale 1.0 on a map from «Новая карта»:
  1. a block made a sliding door from its card: the card's «Створка» row, ready looks and «Свой…»;
  2. «Металл»: every side of the leaf in it, one undo step; «Свой…» from the material window: the same; Ctrl+Z
     gives «Металл» back; the door still slides (its class and keys are as before);
  3. a block made breakable glass: the «Стекло» row; a ready glass other than the first: every side, one step;
  4. saved, reopened: a save of the reopened map is byte for byte the file;
  5. a draft build: both looks in the bsp.
usage: mech_look.py   env WF_EXE"""
import os, struct, sys, glob

SB = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad'
os.environ.setdefault('WF_EXE', SB + '/mattarget/release/rusty-hammer.exe')
sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check, FAILS  # noqa: E402
from mechlib import Run  # noqa: E402

R = Run('sbmat2_look', 1.0)
ed = R.ed


def steps():
    return ed.call(cmd='status').get('undo', 0)


def mats(ids):
    r = ed.call(cmd='mech', op='side_mats', ids=ids)
    return {m.upper() for i in ids for m in r[str(i)]}


def pick_tile(word, skip=()):
    R.wait(lambda: ed.rect('mat:search'), 15)
    ed.click('mat:search', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': word}, frames=10)
    ed.settle(12)
    names = sorted(k for k in ed.rects() if k.startswith('mat:') and k not in ('mat:search', 'mat:only_map', 'mat:pack', 'mat:own_picture', 'mat:paste_picture') and not k.startswith('mat:pack:') and k[4:] not in skip)
    if not names:
        return None
    ed.click(names[0], frames=8)
    ed.settle(8)
    return names[0][4:].upper()


try:
    R.new_map('Вид')
    g = round(max(R.ground_z(x, y) for x in (0, 300) for y in (0, 160)))
    D = R.new_box([0, 0, g], [96, 8, g + 112])
    G = R.new_box([300, 0, g], [396, 8, g + 96])
    R.cam([200, -520, g + 60], [6, 90])

    # 1, 2: a door's leaf
    R.click3((48, 0, g + 56))
    check(R.picked() == [D], 'a click picks the first block')
    R.cclick('mech:make:slide', frames=10)
    ed.key('Escape')
    R.click3((48, 0, g + 56))
    D = (R.picked() or [D])[0]
    o = R.owner(D)
    check(o.get('class') == 'func_door', f'it is a sliding door: {o}')
    check(all(ed.rect(f'mech:look:{k}') for k in (0, 1, 2, 3, 'own')), 'the door card: «Створка» with four looks and «Свой…»')
    print(ed.shot('1_door_card'))
    keys0 = R.head(o['id'])
    n0 = steps()
    R.cclick('mech:look:2', frames=10)
    check(R.wait(lambda: steps() == n0 + 1, 15) and mats([D]) == {'METAL/METALWALL001A'}, f'«Металл»: one step, every side ({mats([D])})')
    n0 = steps()
    R.cclick('mech:look:own', frames=8)
    MA = pick_tile('wood')
    check(bool(MA) and R.wait(lambda: steps() == n0 + 1, 15) and mats([D]) == {MA}, f'«Свой…»: one step, every side in {MA} ({mats([D])})')
    print(ed.shot('2_door_own'))
    R.ctrl('z')
    check(mats([D]) == {'METAL/METALWALL001A'}, f'Ctrl+Z: «Металл» again ({mats([D])})')
    R.ctrl('y')
    o2 = R.owner(D)
    check(o2.get('class') == 'func_door' and R.head(o2['id']) == keys0, 'the door keeps its class and keys')

    # 3: breakable glass
    ed.key('Escape')
    R.click3((348, 0, g + 48))
    check(R.picked() == [G], 'a click picks the second block')
    R.cclick('mech:make:break', frames=10)
    ed.key('Escape')
    R.click3((348, 0, g + 48))
    G = (R.picked() or [G])[0]
    R.cclick('mech:break:mat:0', frames=8)
    check(all(ed.rect(f'mech:break:glass:{k}') for k in (0, 1, 'own')), 'glass: the «Стекло» row')
    n0 = steps()
    R.cclick('mech:break:glass:1', frames=10)
    check(R.wait(lambda: steps() == n0 + 1, 15) and mats([G]) == {'GLASS/GLASSWINDOW001B'}, f'«Мутное»: one step, every side ({mats([G])})')
    print(ed.shot('3_glass'))

    # 4: saved, reopened
    R.save()
    final = open(R.path, 'rb').read()
    R.reopen()
    ed.call(cmd='save')
    R.wait(lambda: not ed.call(cmd='status').get('unsaved'), 30)
    ed.settle(6)
    check(open(R.path, 'rb').read() == final, 'reopened and saved: byte for byte the file')

    # 5: a draft build
    R.draft()
    bsps = sorted(glob.glob(R.W + '/out/**/*.bsp', recursive=True), key=os.path.getmtime)
    if bsps:
        b = open(bsps[-1], 'rb').read()
        ofs, ln = struct.unpack('<ii', b[8 + 43 * 16:16 + 43 * 16])
        names = b[ofs:ofs + ln].decode('latin1').upper()
        check(MA and MA in names and 'GLASS/GLASSWINDOW001B' in names, f'BSP: both looks ({MA and MA in names}, {"GLASS/GLASSWINDOW001B" in names})')
finally:
    ed.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
sys.exit(1 if FAILS else 0)
