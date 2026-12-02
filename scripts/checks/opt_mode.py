"""«Оптимизация» (Alt+7) opens onto its functions, through real input on Widows Field.

- Alt+7: the right panel is «Оптимизация» and starts with a plain answer — «Карта лёгкая» or what is heavy
  and where — above everything else;
- under it the actions as buttons, each with a line on what it does, with the count once counted;
- the tool strip has the actions too, each with its own icon;
- a click on «Невидимые грани» in the strip looks for them at once and the panel shows what it found;
- a click on «Мелкие блоки — в детали» in the panel does the same for its tool;
- «Что тяжёлое» opens its window.

usage: opt_mode.py   (env WF_PORT, WF_SHOTS, WF_TAG)
"""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, until, centre

e = Ed()
e.wait_loaded()
e.settle(30)
e.call(cmd='settings', set={'simple': False})
e.call(cmd='tool', name='select')
e.inp({'key_down': 'Alt'}, {'key': '7'}, {'key_up': 'Alt'}, frames=8)
e.settle(10)


def rects():
    return e.ui().get('rects') or {}


def summary():
    return e.call(cmd='opt', op='summary')


ans = until(lambda: e.mark('opt:answer'), 20)
e.check(ans is not None, 'the panel starts with an answer')
s = until(lambda: (summary().get('plain') or {}).get('text') or None, 20)
pl = summary().get('plain') or {}
e.check(bool(pl.get('text')) and (pl['text'].startswith('Карта лёгкая') or pl['text'].startswith('Тяжело') or pl['text'].startswith('Близко')), f'the answer is plain: «{pl.get("text")}» — {pl.get("more")}')
r = rects()
box = r.get('opt:answer:box')
rows = {k: v for k, v in r.items() if k.startswith('opt:do:')}
e.check(len(rows) >= 7, f'the actions are buttons under it ({sorted(rows)})')
if box and rows:
    e.check(all(v[1] >= box[3] - 0.5 for v in rows.values()), 'the answer is above every action')
    e.check(all(v[3] - v[1] >= 36 for v in rows.values()), 'each action has its line on what it does (two lines tall)')
until(lambda: (summary().get('counts') or None), 60)
e.settle(6)
e.shot('opt_panel')

strip = [k for k in r if k.startswith('tool:')]
want = ['tool:Грани', 'tool:Детали', 'tool:Порталы', 'tool:Дальность', 'tool:Тяжёлое', 'tool:Лимиты']
e.check(all(w in r for w in want), f'the strip has the actions ({strip})')

# ---------------------------------------------------------------- the strip looks at once
t = r.get('tool:Грани')
if e.check(t is not None, 'the strip tile «Грани»'):
    e.click(centre(t), frames=8)
    n = until(lambda: e.call(cmd='opt', op='hidden').get('count') or None, 30)
    shown = until(lambda: rects().get('opt:hidden:apply') or rects().get('opt:hidden:next'), 10)
    e.settle(10)
    e.shot('opt_strip_hidden')
    e.check(n and shown is not None, f'a click on it looks for hidden faces and the panel shows them ({n})')
    sc = rects().get('opt:hidden:scan')
    vr = e.ui().get('view_rect')
    e.check(sc is not None and vr and sc[1] >= vr[1] and sc[3] <= vr[3], f'the panel scrolled to what it found ({sc})')

# ---------------------------------------------------------------- an action in the panel
def to_top():
    box = rects().get('opt:tools')
    if box:
        e.inp({'move': [(box[0] + box[2]) / 2, box[1] + 200]}, *[{'wheel': 6.0} for _ in range(12)], {'wait': 4}, frames=4)
        e.settle(6)


to_top()
d = rects().get('opt:do:opt.detail')
if e.check(d is not None, 'the panel action «Мелкие блоки — в детали»'):
    e.click(centre(d), frames=8)
    n = until(lambda: e.call(cmd='opt', op='detail').get('count') or None, 30)
    shown = until(lambda: rects().get('opt:detail:apply') or rects().get('opt:detail:next'), 10)
    e.settle(10)
    e.shot('opt_panel_detail')
    e.check(n and shown is not None, f'a click on it looks for small blocks and shows them ({n})')

to_top()
h = rects().get('opt:do:view.heavy')
if e.check(h is not None, 'the panel action «Что тяжёлое»'):
    e.click(centre(h), frames=10)
    e.settle(10)
    e.check(until(lambda: e.call(cmd='opt', op='heavy').get('open') or None, 10) is not None, 'it opens «Что тяжёлое»')
    e.shot('opt_heavy')

sys.exit(1 if e.done() else 0)
