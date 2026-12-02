"""Mouse emblems in hints, through real input at 1280×800.

For each place a hint names a mouse action, the `ui` report must carry the action of the tool in hand as an
emblem («[ЛКМ]», «[ПКМ]», «[колесо]», «[тянуть с ЛКМ]», «[тянуть с ПКМ]», «[двойной щелчок ЛКМ]» — the
report writes an emblem in brackets), and the emblems painted that frame (`mouse` in the report) must sit on
the baseline of the letters beside them, be no taller than their line, have the pressed button lit in the
accent and lie inside the window; the status line must not overflow its row. Places: the status line and
«Клавиши сейчас» with nothing selected, a thing selected, placing a model, sculpting, building; the panel
note of «Линейка»; the hover hint of the «Выбор» tile; the cheat sheet (Shift+F1); a lesson step (the first
step of «Осмотреться»). Every place leaves a shot.

usage: ux_mousehints.py   (env WF_PORT, WF_SHOTS, WF_TAG, WF_WINDOW=1280x800)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, centre, until

e = Ed()
e.wait_loaded()
e.settle(20)
e.call(cmd='settings', set={'simple': False, 'keys_panel': True, 'hints': True})
e.call(cmd='ui', lines=True)
e.call(cmd='camera', pos=[-8176, 12108, 1500], ang=[70, 90])
e.settle(10)
vr = e.ui()['view_rect']


def ui():
    return e.ui()


def rows():
    return [(r[0], r[1]) for r in (ui().get('keys_now') or {}).get('rows') or []]


def keys_col():
    return [r[0] for r in rows()]


def lines():
    t = ui().get('texts') or {}
    e.check(not t.get('lines_full'), 'the report holds every painted text of the frame')
    return t.get('lines') or []


def strings(v):
    if isinstance(v, str):
        yield v
    elif isinstance(v, dict):
        for x in v.values():
            yield from strings(x)
    elif isinstance(v, list):
        for x in v:
            yield from strings(x)


def painted():
    return ui().get('mouse') or []


def inside(r, box, slack=1.0):
    return box and r[0] >= box[0] - slack and r[1] >= box[1] - slack and r[2] <= box[2] + slack and r[3] <= box[3] + slack


def emblems_ok(where, need=(), box=None):
    """The emblems painted now: on the letters' baseline, no taller than the line, lit, in the window."""
    e.settle(4)
    p = painted()
    if box is not None:
        p = [x for x in p if inside(x['rect'], box, 2.0)]
    got = sorted({x['act'] for x in p})
    e.check(all(a in got for a in need), f'{where}: emblems {list(need)} painted ({got})')
    off = [x for x in p if x.get('letters') is not None and abs(x['baseline'] - x['letters']) > 0.6]
    e.check(not off, f'{where}: every emblem on the baseline of its letters ({[(x["act"], x["baseline"], x["letters"]) for x in off][:3]})')
    tall = [x for x in p if (x['rect'][3] - x['rect'][1]) > x['height'] + 0.5]
    e.check(not tall, f'{where}: no emblem taller than its line ({tall[:2]})')
    dark = [x for x in p if not x.get('accent')]
    e.check(not dark, f'{where}: the pressed button is lit ({[x["text"] for x in dark][:2]})')
    raw = [t for t in lines() if '{mouse:' in t or '{key:' in t]
    e.check(not raw, f'{where}: no token left unfilled on screen ({raw[:2]})')
    raw = [s for s in strings(ui()) if '{mouse:' in s or '{key:' in s]
    e.check(not raw, f'{where}: no field of the report keeps a raw token ({raw[:2]})')
    return p


def status_fits(where):
    st = e.mark('status')
    t = ui().get('texts') or {}
    cut = [c for c in t.get('cut') or [] if st and inside(c['box'], st, 2.0)]
    over = [o for o in t.get('overlap') or [] if st and (inside(o['a_rect'], st, 2.0) or inside(o['b_rect'], st, 2.0))]
    e.check(not cut and not over, f'{where}: nothing runs over in the status line ({cut[:2]} {over[:2]})')
    p = [x for x in painted() if st and inside(x['rect'], [st[0], st[1] - 4, st[2], st[3] + 4], 0)]
    e.check(all(x['rect'][2] <= st[2] + 1 for x in p), f'{where}: emblems of the status line stay in it')


def clear():
    e.reset_input()
    e.inp({'key': 'Escape'}, frames=3)
    e.call(cmd='select', ids=[], clear=True)
    e.settle(4)


# ---------------------------------------------------------------- nothing selected
clear()
e.inp({'move': centre(vr)}, {'key': 'Q'}, frames=6)
e.settle(8)
hint = ui().get('hint') or ''
e.check('[ЛКМ] по вещи — выбрать' in hint and '[ПКМ] — меню' in hint, f'the status line: «[ЛКМ] по вещи — выбрать · [ПКМ] — меню» ({hint})')
k = keys_col()
e.check('[ЛКМ]' in k and '[тянуть с ЛКМ] по пустому' in k and 'Shift + [ЛКМ]' in k and '[тянуть с ПКМ] + W A S D' in k, f'«Клавиши сейчас» shows the mouse of «Выбор» ({k})')
e.check('щелч' not in ' '.join(k + [hint]).lower(), 'and no click is written in words')
emblems_ok('select: status line', ('left',), e.mark('status'))
emblems_ok('select: keys panel', ('left', 'drag', 'rdrag'), e.mark('keys:panel'))
status_fits('select')
e.shot('select')

# ---------------------------------------------------------------- a thing selected
ids = [x['id'] for x in e.call(cmd='list', query='prop_static', limit=20)['entities']]
e.call(cmd='select', ids=[ids[0]])
e.inp({'move': centre(vr)}, frames=6)
e.settle(8)
hint = ui().get('hint') or ''
e.check('[ПКМ] — всё остальное' in hint, f'one thing selected: «[ПКМ] — всё остальное» ({hint})')
k = keys_col()
e.check('Alt + [ЛКМ]' in k and 'Shift + [ЛКМ]' in k, f'«Клавиши сейчас»: Shift and Alt with the left button ({k})')
emblems_ok('selected', ('left',))
status_fits('selected')
e.shot('selected')
clear()

# ---------------------------------------------------------------- placing a model
m = e.ent(ids[0]).get('model')
e.call(cmd='tool', name='place', model=m)
e.inp({'move': centre(vr)}, {'wait': 4}, frames=6)
e.settle(8)
hint = ui().get('hint') or ''
e.check('[ЛКМ] — поставить' in hint and '[колесо], Z/X — поворот' in hint, f'placing: «[ЛКМ] — поставить · [колесо], Z/X — поворот» ({hint})')
k = keys_col()
e.check('[ЛКМ]' in k and '[колесо] или Z / X' in k, f'«Клавиши сейчас» while placing ({k})')
emblems_ok('place', ('left', 'wheel'))
status_fits('place')
e.shot('place')
e.inp({'key': 'Escape'}, frames=6)
clear()

# ---------------------------------------------------------------- sculpting
e.call(cmd='tool', name='terrain')
e.inp({'move': centre(vr)}, {'wait': 4}, frames=6)
e.settle(8)
k = keys_col()
e.check('[тянуть с ЛКМ] по земле' in k and '[колесо]' in k and 'Shift + [колесо]' in k, f'sculpting: drag, wheel and Shift + wheel ({k})')
# over the map the status line explains what is under the pointer; off it, it gives the tool's hint
e.inp({'move': [vr[2] + 150, vr[3] - 20]}, {'wait': 4}, frames=6)
e.settle(6)
st = e.mark('status')
tool_line = [t for t in lines() if '[тянуть с ЛКМ] по земле; [колесо] — размер, Shift + [колесо] — сила' in t]
e.check(tool_line, f'the status line gives the brush its buttons ({[t for t in lines() if "колесо" in t][:4]})')
emblems_ok('terrain: status line', ('drag', 'wheel'), st)
e.inp({'move': centre(vr)}, {'wait': 4}, frames=6)
emblems_ok('terrain', ('drag', 'wheel'))
status_fits('terrain')
e.shot('terrain')
e.inp({'key': 'Escape'}, frames=6)
clear()

# ---------------------------------------------------------------- building
e.inp({'move': centre(vr)}, {'key': 'K'}, frames=6)
e.settle(10)
k = keys_col()
e.check(any(x.startswith('[ЛКМ] … [ЛКМ]') for x in k) and '[ПКМ]' in k, f'«Строить»: two clicks and the right button ({k})')
emblems_ok('build', ('left', 'right'))
status_fits('build')
e.shot('build')
e.inp({'key': 'Escape'}, frames=6)
clear()

# ---------------------------------------------------------------- «Линейка»: a note in the panel
e.inp({'move': centre(vr)}, {'key': 'R'}, frames=6)
e.settle(10)
note = [t for t in lines() if 'первую точку' in t]
e.check(note and '[ЛКМ]' in note[0], f'the panel note of «Линейка»: «Поставьте первую точку: [ЛКМ] по нужному месту» ({note})')
pn = [x for x in painted() if 'первую точку' in x['text']]
e.check(pn and pn[0]['rect'][0] > vr[2] - 5, f'its emblem is drawn in the panel on the right ({[x["rect"] for x in pn]})')
emblems_ok('measure', ('left',))
e.shot('measure')
e.inp({'key': 'Escape'}, frames=6)
clear()

# ---------------------------------------------------------------- hover hint of the «Выбор» tile
t = e.mark('tool:Выбор')
if e.check(t is not None, 'the «Выбор» tile is on the strip'):
    e.inp({'move': centre(t)}, {'wait': 30}, frames=6)
    time.sleep(1.2)
    e.settle(6)
    tip = [x for x in lines() if '— выбрать' in x and 'по вещи — двигать' in x]
    e.check(tip and '[ЛКМ] — выбрать' in tip[0] and '[тянуть с ЛКМ] по вещи — двигать' in tip[0] and '[ПКМ] — меню' in tip[0], f'its hover hint shows the buttons ({tip})')
    tp = [x for x in painted() if 'по вещи — двигать' in x['text']]
    e.check({x['act'] for x in tp} >= {'left', 'drag', 'right'}, f'and paints them ({sorted({x["act"] for x in tp})})')
    emblems_ok('tooltip')
    e.shot('tooltip')
    e.inp({'move': centre(vr)}, frames=6)

# ---------------------------------------------------------------- cheat sheet
e.inp({'move': centre(vr)}, {'key_down': 'Shift'}, {'key': 'F1'}, {'key_up': 'Shift'}, frames=8)
e.settle(10)
if e.check(until(lambda: (ui().get('windows') or {}).get('keys'), 3), 'Shift+F1 opens the cheat sheet'):
    sheet = [x for x in lines() if x.startswith('[тянуть с ПКМ]') or x.startswith('[колесо]') or x.startswith('Ctrl + [колесо]') or x.startswith('Alt + [ЛКМ]')]
    e.check(len(sheet) >= 4, f'the mouse rows of the sheet show emblems ({sheet})')
    emblems_ok('cheat sheet', ('rdrag', 'right', 'wheel', 'left'))
    t = ui().get('texts') or {}
    e.check(not t.get('cut') and not t.get('overlap'), f'nothing cut or overlapping with the sheet open ({(t.get("cut") or [])[:2]} {(t.get("overlap") or [])[:2]})')
    e.shot('sheet')
    e.inp({'key_down': 'Shift'}, {'key': 'F1'}, {'key_up': 'Shift'}, frames=8)
    e.settle(6)

# ---------------------------------------------------------------- a lesson step
r = e.mark('top:lessons')
if e.check(r is not None, 'the top bar has «Обучение»'):
    e.click(centre(r), frames=10)
    p = until(lambda: e.mark('lesson:pick:look'), 10)
    if e.check(p is not None, 'the lesson list is open'):
        e.click(centre(p), frames=10)
        lesson = lambda: ui().get('lesson') or {}
        e.check(until(lambda: lesson().get('id') == 'look', 120), f'«Осмотреться» runs ({lesson()})')
        e.settle(30)
        say = lesson().get('say') or ''
        e.check(say.startswith('Зажмите [ПКМ] над картой'), f'step 1 shows the right button held over the map ({say})')
        card = e.mark('lesson:card')
        emblems_ok('lesson step', ('right',), card)
        t = ui().get('texts') or {}
        cut = [c for c in t.get('cut') or [] if card and inside(c['box'], card, 2.0)]
        e.check(not cut, f'the step card text fits ({cut[:2]})')
        kp = e.mark('keys:panel')
        e.check(kp is not None and card is not None and (kp[3] <= card[1] + 1 or kp[1] >= card[3] - 1 or kp[2] <= card[0] + 1 or kp[0] >= card[2] - 1), f'«Клавиши сейчас» stands clear of the step card ({kp} / {card})')
        over = [o for o in t.get('overlap') or [] if card and kp and (inside(o['a_rect'], card, 2.0) or inside(o['b_rect'], card, 2.0))]
        e.check(not over, f'no text of the panel lies over the card ({over[:2]})')
        e.shot('lesson')

sys.exit(1 if e.done() else 0)
