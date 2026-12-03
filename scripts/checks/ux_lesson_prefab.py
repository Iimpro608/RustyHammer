"""«Обучение» → «Своя заготовка: запомнить и поставить» by real input: a click on the drum and a Shift+click on the
crate the lesson put down, «Сохранить как заготовку» on the card, a name typed and «Запомнить»; then «Каталог» →
«Заготовки» → the new prefab and two clicks on the ringed ground. Asserts the result: the prefab is in the list
with two things, each click put a drum and a crate at its ring (three of each on the map), one undo step each;
«Назад» on the first copy takes it back and «Показать» puts it again.

usage: ux_lesson_prefab.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import math, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('prefab')
e = L.e
L.start()
Z = L.ground(0, 0)


def things(m):
    return (e.call(cmd='list', model=m) or {}).get('entities') or []


def near(m, x, y, far=160):
    return [t for t in things(m) if math.hypot(t['origin'][0] - x, t['origin'][1] - y) < far]


def placed():
    return all(near(m, x, -160) for m in ('oildrum001', 'wood_crate001a') for x in (-224, 224))


L.aim([56, -260, Z + 160], [24, 90])
L.tap(L.px([96, 160, Z + 24]))
p = L.px([16, 160, Z + 20])
e.inp({'move': [p[0] + 4, p[1] + 3]}, {'wait': 2}, {'move': p}, {'wait': 4}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=10)
L.done(0, 'the drum and the crate picked')
L.click('card:Сохранить как заготовку', frames=10)
L.done(1, 'the prefab dialog')
L.click('prefab:name', frames=4)
e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Бочка и ящик'}, frames=6)
L.click('prefab:save', frames=10)
L.done(2, 'the prefab saved')
lst = e.call(cmd='prefab', op='list')
items = lst if isinstance(lst, list) else (lst or {}).get('items') or []
mine = [p for p in items if p.get('name') == 'Бочка и ящик']
e.check(bool(mine) and mine[-1].get('things') == 2, f'the prefab is in the list with two things ({[(p.get("name"), p.get("things")) for p in items][-3:]})')
slug = mine[-1].get('slug') if mine else None

e.inp({'key': 'Escape'}, frames=4)
for m in ('seg:Вещи', 'seg:Каталог', 'cat:prefabs'):
    if L.rects().get(m):
        L.click(m, frames=8)
L.click(f'prefab:item:{slug}', frames=10)
L.done(3, 'the prefab in hand')
L.aim([0, -800, Z + 500], [32, 90])


def copy_at(x):
    return all(near(m, x, -160) for m in ('oildrum001', 'wood_crate001a'))


L.tap(L.px([-224, -160, L.ground(-224, -160)]))
e.settle(6)
L.done(4, 'a copy on the left ring')
e.check(copy_at(-224), f'a drum and a crate at the left ring ({[t["origin"] for t in things("oildrum001")]})')
L.back_show(4, 'Заготовка «*»', test=lambda: copy_at(-224), what='the left copy')
L.tap(L.px([224, -160, L.ground(224, -160)]))
e.settle(6)
L.done(5, 'a copy on the right ring')
e.check(placed(), f'a drum and a crate at each ring ({[t["origin"] for t in things("oildrum001")]})')
e.check(len(things('oildrum001')) == 3 and len(things('wood_crate001a')) == 3, 'three of each on the map')
e.check(L.labels('Заготовка «Бочка и ящик»') == 2, 'one undo step per copy')
e.shot('prefab_placed')
L.end_card(nxt='mech')
sys.exit(L.finish())
