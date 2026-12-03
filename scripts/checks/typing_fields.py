"""Typed numbers and names are not lost, through real input, on a map from «Новая карта».

Three fields of three parts of the editor, each typed into without Enter:
- «Ширина» in «Размер и место» of a block (a brush: free blocks);
- «Вполсилы до» of a lamp (a thing: the light card);
- the name of an area in «Области» (the map itself: build areas).
For each: typed, then Ctrl+S — the file has the value, and it is there after the map is opened again; typed,
then a click on another thing in the view — the first takes the value in one undo step, the click picks the
other thing, which keeps its own value. The width of two blocks picked together goes to those two when the pick
moves on before it is written.
Usage: typing_fields.py [scale]."""
import os, sys

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import check  # noqa: E402
from mechlib import Run, vmf_ents, by_class  # noqa: E402

M = 52.4934
scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
R = Run('sbtyping', scale)
ed = R.ed


def typed(mark, text, card=True):
    if card:
        R.cclick(mark, frames=4)
    else:
        ed.click(mark, frames=4)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': text}, frames=6)
    check(ed.ui().get('typing'), f'{mark}: the field is being typed into')


def save_typed():
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=12)
    check(R.wait(lambda: not ed.call(cmd='status').get('unsaved'), 20), 'Ctrl+S in the field saves')


def width(b):
    ed.call(cmd='brush', op='select', ids=[b])
    ed.settle(4)
    lo, hi = ed.call(cmd='brush', op='info')['bounds']
    return hi[0] - lo[0]


def span(*ids):
    xs = []
    for b in ids:
        ed.call(cmd='brush', op='select', ids=[b])
        lo, hi = ed.call(cmd='brush', op='info')['bounds']
        xs += [lo[0], hi[0]]
    return max(xs) - min(xs)


def thing(i):
    return ed.call(cmd='list', expr=f'id={i}', limit=1)['entities'][0]


def undo_n():
    return len(ed.call(cmd='history')['undo'])


def areas():
    return (ed.ui().get('cordon') or {}).get('list') or []


def area_field():
    """The name field of the first area, brought into the panel's sight."""
    if not ed.rect('cordon:area:0:name'):
        ed.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
    r = ed.wait_rect('cordon:area:0:name')
    if r:
        ed.scroll_to(r, 'cordon:area:0:name', area='opt:tools')
        # where the field stands once the panel has stopped moving
        ed.settle(4)
        r = ed.wait_rect('cordon:area:0:name')
    return r


try:
    R.new_map('Поля')
    g = round(max(R.ground_z(x, y) for x in (0, 64, 200, 264) for y in (0, 64)))
    A = R.new_box([0, 0, g], [64, 64, g + 64])
    B = R.new_box([200, 0, g], [264, 64, g + 64])
    C = R.new_box([100, 120, g], [164, 184, g + 64])
    L1 = R.place('light', [32, 260, g + 48])
    L2 = R.place('light', [232, 260, g + 48])
    ed.call(cmd='cordon', op='add', lo=[-300, -300, g - 64], hi=[600, 600, g + 512])
    R.save()
    CAM = ([132, -420, g + 300], [30, 90])
    R.cam(*CAM)

    # 1. a block's width: typed, Ctrl+S, opened again
    R.click3((32, 32, g + 64))
    check(R.picked() == [A], f'a click picks the first block: {R.picked()}')
    typed('brush:width', '3')
    save_typed()
    R.reopen()
    R.cam(*CAM)
    w = width(A)
    check(abs(w - round(3 * M)) <= 1.01, f'opened again: the block is 3 m wide: {w}')
    print(ed.shot('1_width_saved'))
    # typed, then a click on the other block
    ed.call(cmd='brush', op='select', ids=[A])
    ed.settle(6)
    typed('brush:width', '2')
    n = undo_n()
    R.click3((232, 32, g + 64))
    R.wait(lambda: not ed.ui().get('typing'), 5)
    check(R.picked() == [B], f'the click picks the other block: {R.picked()}')
    check(undo_n() == n + 1, f'one undo step ({undo_n() - n})')
    check(abs(width(B) - 64) <= 0.01, f'the other block keeps its width: {width(B)}')
    check(abs(width(A) - round(2 * M)) <= 1.01, f'the first block took 2 m: {width(A)}')
    ed.key('Escape')
    # two blocks picked together: their common width goes to those two, though the pick changed before the write
    both = span(A, B)
    ed.call(cmd='brush', op='select', ids=[A, B])
    ed.settle(6)
    typed('brush:width', '6')
    n = undo_n()
    ed.call(cmd='brush', op='select', ids=[C])
    R.wait(lambda: not ed.ui().get('typing'), 5)
    check(undo_n() == n + 1, f'two blocks: one undo step ({undo_n() - n})')
    check(abs(width(C) - 64) <= 0.01, f'two blocks: the block picked after keeps its width: {width(C)}')
    now = span(A, B)
    check(abs(now - round(6 * M)) <= 2.01 and abs(now - both) > 1, f'two blocks: together 6 m wide: {both} -> {now}')
    wa = width(A)
    ed.key('Escape')

    # 2. a lamp's reach: typed, Ctrl+S, opened again
    ed.call(cmd='select', ids=[L1])
    ed.settle(6)
    typed('card:light:fifty', '5')
    save_typed()
    lights = {e['kv'].get('id'): e['kv'] for e in by_class(vmf_ents(open(R.path, encoding='utf-8').read()), 'light')}
    check(lights.get(str(L1), {}).get('_fifty_percent_distance') == str(round(5 * M)), f'the file: half strength at 5 m: {lights.get(str(L1))}')
    R.reopen()
    R.cam(*CAM)
    check(R.head(L1).get('_fifty_percent_distance') == str(round(5 * M)), f'opened again: {R.head(L1).get("_fifty_percent_distance")}')
    print(ed.shot('2_reach_saved'))
    ed.call(cmd='select', ids=[L1])
    ed.settle(6)
    was2 = R.head(L2).get('_fifty_percent_distance')
    typed('card:light:fifty', '7')
    n = undo_n()
    R.click3((232, 260, g + 48))
    R.wait(lambda: not ed.ui().get('typing'), 5)
    check(thing(L2)['selected'] and not thing(L1)['selected'], 'the click picks the other lamp')
    check(undo_n() == n + 1, f'one undo step ({undo_n() - n})')
    check(R.head(L1).get('_fifty_percent_distance') == str(round(7 * M)), f'the first lamp took 7 m: {R.head(L1).get("_fifty_percent_distance")}')
    check(R.head(L2).get('_fifty_percent_distance') == was2, f'the other lamp keeps its own: {R.head(L2).get("_fifty_percent_distance")} (was {was2})')
    print(ed.shot('2_reach_away'))
    ed.key('Escape')

    # 3. an area's name: typed, Ctrl+S, opened again
    r = area_field()
    check(r is not None, '«Области» shows the first area\'s name field')
    if r is not None:
        ed.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=4)
        ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Двор'}, frames=6)
        check(ed.ui().get('typing'), 'the name is being typed')
        save_typed()
        check('"Двор"' in open(R.path, encoding='utf-8').read(), 'the file has the area named «Двор»')
        R.reopen()
        R.cam(*CAM)
        check(R.wait(lambda: areas() and areas()[0]['name'] == 'Двор', 10), f'opened again: {[a["name"] for a in areas()]}')
        r = area_field()
        print(ed.shot('3_name_saved'))
        ed.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=4)
        ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Сад'}, frames=6)
        n = undo_n()
        R.click3((32, 32, g + 64))
        R.wait(lambda: not ed.ui().get('typing'), 5)
        check(R.wait(lambda: areas()[0]['name'] == 'Сад', 5), f'a click in the view: the area took «Сад»: {[a["name"] for a in areas()]}')
        check(undo_n() == n + 1, f'one undo step ({undo_n() - n})')
        check(R.picked() == [A], f'the same click picks the block: {R.picked()}')
        check(abs(width(A) - wa) <= 0.01, f'the block is as it was: {width(A)} (was {wa})')
        print(ed.shot('3_name_away'))
finally:
    R.done()
