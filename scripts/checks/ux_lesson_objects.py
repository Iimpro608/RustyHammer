"""«Обучение» → «Свет, огонь и свои заготовки» by real input, part by part, each result read back from the map:
1 «Свет и время суток» — a torch by the wall; «Мир» → dusk, night, mist, and back to day (the world reports each);
2 «Огонь, звук и точка появления» — fire, a sound and a spawn point each on its ring, fire and spawn on the ground,
  the sound has a sound to play («Назад»/«Показать» on it), one more spawn point than the new map had;
3 «Своя заготовка» — the drum and the crate saved as «Бочка и ящик» (two things), two copies on the rings
  («Назад»/«Показать» on the first), one undo step per copy.

usage: ux_lesson_objects.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import math, sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('objects')
e = L.e
L.start()


def weather():
    w = e.call(cmd='world', op='info') or {}
    return w.get('preset') or w.get('weather')


def of(cls):
    return (e.call(cmd='list', **{'class': cls}) or {}).get('entities') or []


# ---------------------------------------------------------------- 1 light and time of day
L.part(0, 1, 3, 'Свет и время суток')
Z = L.ground(0, 96)
L.aim([0, -500, Z + 300], [25, 90])
lights0 = len([t for t in of('light')])
L.click('group:light')
L.click('tool:Поставить')
L.done(0, '«Свет» → «Поставить» in hand')
L.click('lamp:kind:torch', frames=6)
L.tap_w([0, 96, Z])
L.done(1, 'a torch by the wall')
e.check(len(of('light')) == lights0 + 1, f'one more light on the map ({lights0} -> {len(of("light"))})')
e.shot('objects_torch')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
L.click('tab:world', frames=10)
for k, code in enumerate(('dusk', 'moon_night', 'misty_morning', 'day')):
    L.click(f'world:preset:{code}', frames=10)
    L.done(2 + k, f'«Мир» → {code}')
    e.check(weather() == code, f'the world is {code} now ({weather()})')
    if code != 'day':
        e.shot(f'objects_{code}')

# ---------------------------------------------------------------- 2 fire, sound, spawn
TY = 842
L.part(6, 2, 3, 'Огонь, звук и точка появления')
Z = L.ground(0, TY)
L.aim([0, TY - 692, Z + 400], [35, 90])
e.shot('objects_part2')


def at(cls, x, y, far=96):
    return [t for t in of(cls) if math.hypot(t['origin'][0] - x, t['origin'][1] - y) < far]


spawns0 = len(of('info_player_start'))
e.check(L.wait_mark('group:game', tries=20) is not None, '«Объекты» is on the strip')
L.click('group:game', frames=6)
L.done(6, 'the catalogue of «Объекты» in hand')
for k, (kind, word, cls, x) in enumerate([('fire', 'огонь', 'env_fire', -192), ('sound', 'звук', 'ambient_generic', 0), ('spawn', 'появ', 'info_player_start', 192)]):
    L.click('thing:find', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'A'}, {'key_up': 'Control'}, {'key': 'Backspace'}, {'text': word}, frames=8)
    L.reach(f'thing:kind:{kind}', area='thing:panel')
    L.click(f'thing:kind:{kind}', frames=6)
    L.tap_w([x, TY, L.ground(x, TY)])
    L.done(7 + k, f'{cls} on its ring')
    got = at(cls, x, TY)
    e.check(len(got) == 1, f'one {cls} at its ring ({[t["origin"] for t in of(cls)]})')
    if got and cls != 'ambient_generic':
        dz = got[0]['origin'][2] - L.ground(x, TY)
        e.check(-2 <= dz <= 8, f'{cls} stands on the ground ({dz:.1f})')
    if cls == 'ambient_generic' and got:
        kv = dict((e.call(cmd='io', op='get', ent=got[0]['id']) or {}).get('kv') or [])
        e.check(bool(kv.get('message')), f'the sound has a sound to play ({kv.get("message")})')
        L.back_show(8, 'Новая вещь', test=lambda: len(at('ambient_generic', 0, TY)) == 1, what='the sound')
e.check(len(of('info_player_start')) == spawns0 + 1, f'one more spawn point ({spawns0} -> {len(of("info_player_start"))})')
e.shot('objects_things')

# ---------------------------------------------------------------- 3 own prefab
OX = 1000
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=6)
L.part(10, 3, 3, 'Своя заготовка')
Z = L.ground(OX, 0)


def things(m):
    return (e.call(cmd='list', model=m) or {}).get('entities') or []


def near(m, x, y, far=160):
    return [t for t in things(m) if math.hypot(t['origin'][0] - x, t['origin'][1] - y) < far]


def copy_at(x):
    return all(near(m, x, -160) for m in ('oildrum001', 'wood_crate001a'))


L.aim([OX + 56, -260, Z + 160], [24, 90])
L.tap_w([OX + 96, 160, Z + 24])
L.fit([[OX + 16, 160, Z + 20]])
p = L.px([OX + 16, 160, Z + 20])
L.free(p)
e.inp({'move': [p[0] + 4, p[1] + 3]}, {'wait': 2}, {'move': p}, {'wait': 4}, {'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}, frames=10)
L.done(10, 'the drum and the crate picked')
L.click('card:Сохранить как заготовку', frames=10)
L.done(11, 'the prefab dialog')
L.click('prefab:name', frames=4)
e.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Бочка и ящик'}, frames=6)
L.click('prefab:save', frames=10)
L.done(12, 'the prefab saved')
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
L.done(13, 'the prefab in hand')
L.aim([OX, -800, Z + 500], [32, 90])
L.tap_w([OX - 224, -160, L.ground(OX - 224, -160)])
e.settle(6)
L.done(14, 'a copy on the left ring')
e.check(copy_at(OX - 224), 'a drum and a crate at the left ring')
L.back_show(14, 'Заготовка «*»', test=lambda: copy_at(OX - 224), what='the left copy')
L.tap_w([OX + 224, -160, L.ground(OX + 224, -160)])
e.settle(6)
L.done(15, 'a copy on the right ring')
e.check(copy_at(OX - 224) and copy_at(OX + 224), 'a drum and a crate at each ring')
e.check(len(things('oildrum001')) == 3 and len(things('wood_crate001a')) == 3, 'three of each on the map')
e.check(L.labels('Заготовка «Бочка и ящик»') == 2, 'one undo step per copy')
e.shot('objects_prefab')
L.end_card(nxt='mechs', guide=['tool.light', 'world.panel', 'tool.thing'])
sys.exit(L.finish())
