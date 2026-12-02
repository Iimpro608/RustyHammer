"""«Крутится» and «Поворачивается» through input, on a map from «Новая карта».

A wheel block becomes «Крутится»: a func_rotating about its middle, ten turns a minute, spinning from the start.
Three axis rings are drawn on it; a click on the red ring turns it about X, on the green one about Y (one undo
each). The speed typed as 30 turns a minute is 180 degrees a second; «В начале игры: стоит» and «В другую
сторону» set their flags; «Показать движение» plays the spin. A button «Переключить»s it. A second block becomes
«Поворачивается»: a func_door_rotating about its middle by 90 degrees, its angle typed as 45. Save: the file only
gains and holds the recipe; reopen shows the same cards with the same numbers. A door that turns about its
middle made elsewhere (no editor key) reads as «Поворачивается». A draft build passes; the BSP holds both with
their keys and the button's row.
Usage: mech_spin.py [scale]."""
import math, os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check  # noqa: E402
from mechlib import Run, vmf_ents, by_class, names_ok  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbmech_spin', scale)
ed = R.ed


def flags(i):
    return int(R.head(i).get('spawnflags', '0'))


def ring_pt(c, r, a, deg=45):
    t = math.radians(deg)
    s, co = math.sin(t) * r, math.cos(t) * r
    return [(c[0] + co, c[1] + s, c[2]), (c[0], c[1] + co, c[2] + s), (c[0] + co, c[1], c[2] + s)][a]


try:
    R.new_map('Колесо')
    g = round(max(R.ground_z(x, y) for x in (0, 8, 200, 264) for y in (0, 64, -80)))
    W = R.new_box([0, 0, g + 40], [8, 64, g + 104])
    T = R.new_box([200, 0, g], [264, 64, g + 8])
    K = R.new_box([100, -80, g], [116, -72, g + 40])
    R.cam([-260, -260, g + 200], [25, 45])

    # 1. the wheel spins
    R.click3((4, 32, g + 72))
    check(R.picked() == [W], 'a click picks the block')
    check(ed.rect('mech:make:spin') is not None, 'the card offers «Крутится»')
    R.cclick('mech:make:spin', frames=10)
    wheel = R.owner(R.picked()[0]).get('id') if R.picked() else None
    wb = R.picked()
    k = R.head(wheel) if wheel else {}
    check(k.get('classname') == 'func_rotating' and k.get('origin') == f'4 32 {g + 72}' and k.get('maxspeed') == '60' and k.get('spawnflags') == '1',
          f'about its middle, ten turns a minute, from the start, about up: {k}')
    check(ed.rect('mech:axis:z') and ed.rect('mech:num:rpm') and ed.rect('mech:spin:start:on') and ed.rect('mech:preview'), 'its card: axis, speed, start, show')
    print(ed.shot('1_spin_card'))

    # 2. the rings: a click on the red one, then the green one
    c = [4, 32, g + 72]
    r = math.sqrt(8 ** 2 + 64 ** 2 + 64 ** 2) / 2 + 12
    # below the middle: the bar of block actions floats over the top of the rings
    R.click3(ring_pt(c, r, 1, -60))
    check(flags(wheel) == 1 | 4, f'the red ring: about X: {flags(wheel)}')
    check(wb and R.picked() == wb, f'the ring click keeps the selection: {R.picked()} {wb}')
    print(ed.shot('2_axis_x'))
    R.click3(ring_pt(c, r, 2, -30))
    check(flags(wheel) == 1 | 8, f'the green ring: about Y: {flags(wheel)}')
    R.ctrl('z')
    check(flags(wheel) == 1 | 4, f'one undo: about X again: {flags(wheel)}')
    R.cclick('mech:axis:x', frames=6)
    check(flags(wheel) == 1 | 4, 'the chip of the axis it has changes nothing')

    # 3. speed, start, reverse, preview
    R.cclick('mech:num:rpm', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '30.0'}, {'key': 'Enter'}, frames=8)
    check(R.head(wheel).get('maxspeed') == '180', f'«30.0» typed with a dot: 30 turns a minute: {R.head(wheel).get("maxspeed")}')
    R.cclick('mech:spin:start:off', frames=6)
    check(flags(wheel) & 1 == 0, 'stands at the start')
    R.cclick('mech:reverse', frames=6)
    check(flags(wheel) == 4 | 2, f'the other way: {flags(wheel)}')
    check(ed.rect('mech:spin:through') is not None, 'the card offers «Сквозь неё можно пройти», off by default')
    R.cclick('mech:spin:through', frames=6)
    check(flags(wheel) == 4 | 2 | 64, f'«Сквозь неё можно пройти»: not solid: {flags(wheel)}')
    R.ctrl('z')
    check(flags(wheel) == 4 | 2, f'one undo: solid again: {flags(wheel)}')
    R.cclick('mech:spin:through', frames=6)
    R.cclick('mech:preview', frames=2)
    time.sleep(0.4)
    print(ed.shot('3_preview_a'))
    time.sleep(0.4)
    print(ed.shot('3_preview_b'))
    time.sleep(1.5)
    ed.key('Escape')

    # 4. a button toggles it
    R.click3((108, -80, g + 20))
    R.cclick('mech:make:button', frames=10)
    btn = R.owner(R.picked()[0]).get('id') if R.picked() else None
    R.cclick('mech:add', frames=6)
    R.click3((4, 32, g + 72))
    check(ed.rect('mech:act:Toggle') is not None, 'the wheel is taken: «Переключить» offered')
    R.cclick('mech:act:Toggle', frames=10)
    wname = R.head(wheel).get('targetname')
    rows = [(l['row']['event'], l['row']['target'], l['row']['input']) for l in R.links(btn)['links']] if btn else []
    check(wname and rows == [('OnPressed', wname, 'Toggle')], f'the button toggles the wheel: {rows}')
    ed.key('Escape')

    # 5. a part that turns by an angle
    R.click3((232, 32, g + 8))
    check(ed.rect('mech:make:turn') is not None, 'the card offers «Поворачивается»')
    R.cclick('mech:make:turn', frames=10)
    tp = R.owner(R.picked()[0]).get('id') if R.picked() else None
    k = R.head(tp) if tp else {}
    check(k.get('classname') == 'func_door_rotating' and k.get('origin') == f'232 32 {g + 4}' and k.get('distance') == '90' and k.get('rh_mech') == 'turn',
          f'about its middle by 90°: {k}')
    check(ed.rect('mech:axis:z') and ed.rect('mech:num:distance') and ed.rect('mech:turn:use'), 'its card: axis, angle, by E')
    R.cclick('mech:num:distance', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '45'}, {'key': 'Enter'}, frames=8)
    check(R.head(tp).get('distance') == '45', f'45° typed: {R.head(tp).get("distance")}')
    print(ed.shot('5_turn_card'))
    R.cclick('mech:preview', frames=2)
    time.sleep(0.6)
    print(ed.shot('5_turn_preview'))
    time.sleep(2.5)
    ed.key('Escape')

    # 6. save: the recipe
    R.save()
    R.kept_as_written()
    text = open(R.path, encoding='utf-8').read()
    ents = vmf_ents(text)
    rot = by_class(ents, 'func_rotating')
    check(len(rot) == 1 and rot[0]['kv'].get('maxspeed') == '180' and rot[0]['kv'].get('spawnflags') == '70' and rot[0]['kv'].get('origin') == f'4 32 {g + 72}',
          f'the file: the wheel: {rot and rot[0]["kv"]}')
    dr = by_class(ents, 'func_door_rotating')
    check(len(dr) == 1 and dr[0]['kv'].get('distance') == '45' and dr[0]['kv'].get('spawnflags') == '288', f'the file: the turning part, toggles and opens by E: {dr and dr[0]["kv"]}')
    bt = by_class(ents, 'func_button')
    check(len(bt) == 1 and [x[:3] for x in bt[0]['out']] == [('OnPressed', wname, 'Toggle')], f'the file: the button row: {bt and bt[0]["out"]}')
    names, dangling = names_ok(ents)
    check(not dangling, f'every target resolves: {dangling}')

    # 7. reopen: the same cards
    R.reopen()
    R.cam([-260, -260, g + 200], [25, 45])
    R.click3((4, 32, g + 72))
    check(ed.rect('mech:axis:x') and ed.rect('mech:spin:start:off'), 'reopened: the wheel card')
    check(flags(wheel) & 64 == 64, 'reopened: still passable')
    print(ed.shot('7_reopened'))
    ed.key('Escape')

    # 8. a part turning about its middle made elsewhere
    t2 = '\n'.join(l for l in text.split('\n') if l.strip() != '"rh_mech" "turn"')
    check('rh_mech' not in t2, 'the editor key is gone from the copy')
    open(R.path, 'w', encoding='utf-8').write(t2)
    R.reopen()
    R.cam([-260, -260, g + 200], [25, 45])
    R.click3((232, 32, g + 8))
    check(ed.rect('mech:turn:use') is not None and ed.rect('mech:axis:z') is not None, 'a door turning about its middle reads as «Поворачивается»')
    print(ed.shot('8_foreign_turn'))
    ed.key('Escape')

    # 9. the BSP
    bents = R.draft()
    if bents:
        log = R.build_log.lower()
        check('leaked' not in log and 'invalid solid' not in log, 'no leak, no invalid solid in the build log')
        br = by_class(bents, 'func_rotating')
        check(len(br) == 1 and br[0]['kv'].get('maxspeed') == '180' and br[0]['kv'].get('spawnflags') == '70' and br[0]['kv'].get('model', '').startswith('*'), f'BSP: the wheel: {br and br[0]["kv"]}')
        bd = by_class(bents, 'func_door_rotating')
        check(len(bd) == 1 and bd[0]['kv'].get('distance') == '45', f'BSP: the turning part: {bd and bd[0]["kv"]}')
        bb = by_class(bents, 'func_button')
        check(len(bb) == 1 and bb[0]['out'] and bb[0]['out'][0][2] == 'Toggle', f'BSP: the button toggles it: {bb and bb[0]["out"]}')

    # 10. «NaN» is not a number; «2,5» typed and Ctrl+S without Enter saves 2,5 turns a minute
    if ed.rect('job:close'):
        ed.click('job:close', frames=6)
    R.cam([-260, -260, g + 200], [25, 45])
    R.click3((4, 32, g + 72))
    before = R.head(wheel).get('maxspeed')
    R.cclick('mech:num:rpm', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'NaN'}, {'key': 'Enter'}, frames=8)
    check(R.head(wheel).get('maxspeed') == before, f'«NaN» typed: the speed stays: {R.head(wheel).get("maxspeed")}')
    R.cclick('mech:num:rpm', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'inf'}, {'key': 'Enter'}, frames=8)
    check(R.head(wheel).get('maxspeed') == before, f'«inf» typed: the speed stays: {R.head(wheel).get("maxspeed")}')
    R.cclick('mech:num:rpm', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '2,5'}, frames=4)
    check(ed.ui().get('typing'), 'the field is being typed into')
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=12)
    check(R.wait(lambda: not ed.call(cmd='status').get('unsaved'), 20), 'Ctrl+S in the field saves')
    rot = by_class(vmf_ents(open(R.path, encoding='utf-8').read()), 'func_rotating')
    check(rot and rot[0]['kv'].get('maxspeed') == '15', f'the file has what was typed: 2,5 turns a minute: {rot and rot[0]["kv"].get("maxspeed")}')
    R.reopen()
    check(R.head(wheel).get('maxspeed') == '15', f'reopened: 2,5 turns a minute: {R.head(wheel).get("maxspeed")}')
    R.cam([-260, -260, g + 200], [25, 45])
    R.click3((4, 32, g + 72))
    print(ed.shot('10_typed_saved'))
    # typed, then a click on another thing: the number goes to the wheel, the same click picks the other part
    R.cclick('mech:num:rpm', frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': '5'}, frames=4)
    n = len(ed.call(cmd='history')['undo'])
    R.click3((232, 32, g + 8))
    R.wait(lambda: not ed.ui().get('typing'), 5)
    check(R.head(wheel).get('maxspeed') == '30', f'a click away: the wheel took 5 turns a minute: {R.head(wheel).get("maxspeed")}')
    check(len(ed.call(cmd='history')['undo']) == n + 1, 'one undo step')
    other = R.head(R.owner(R.picked()[0]).get('id')) if R.picked() else {}
    check(other.get('classname') == 'func_door_rotating' and other.get('distance') == '45', f'the other part is picked and keeps its own numbers: {other.get("classname")} {other.get("distance")}')
    R.ctrl('z')
    check(R.head(wheel).get('maxspeed') == '15', f'one undo: the wheel back to 2,5 turns a minute: {R.head(wheel).get("maxspeed")}')
finally:
    R.done()
