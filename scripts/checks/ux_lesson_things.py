"""«Обучение» → «Огонь, звук и точка появления» by real input: «Вещи» → «Игровые», a word typed into the search, «Огонь» and a
click on the ringed ground, «Звук в точке» and a click beside it, «Точка появления игрока» and a click on the
third ring. Asserts the
result: an env_fire, an ambient_generic with a sound and a second info_player_start, each within a hand's miss of
its ring and standing on the ground; «Назад» on the sound takes it away and «Показать» puts it back.

usage: ux_lesson_things.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import math, sys
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

L = Lesson('things')
e = L.e
L.start()
Z = L.ground(0, 0)
L.aim([0, -500, Z + 400], [35, 90])


def of(cls):
    return (e.call(cmd='list', **{'class': cls}) or {}).get('entities') or []


def at(cls, x, y, far=96):
    return [t for t in of(cls) if math.hypot(t['origin'][0] - x, t['origin'][1] - y) < far]


spawns0 = len(of('info_player_start'))
if not L.rects().get('tool:Игровые'):
    if not L.rects().get('group:more:things'):
        L.click('group:things', frames=6)
    if not L.rects().get('tool:Игровые'):
        L.click('group:more:things', frames=6)
L.click('tool:Игровые')
L.done(0, '«Игровые» in hand')
for k, (kind, word, cls, x) in enumerate([('fire', 'огонь', 'env_fire', -192), ('sound', 'звук', 'ambient_generic', 0), ('spawn', 'появ', 'info_player_start', 192)]):
    L.click('thing:find', frames=4)
    e.inp({'key_down': 'Control'}, {'key': 'A'}, {'key_up': 'Control'}, {'key': 'Backspace'}, {'text': word}, frames=8)
    e.reach(f'thing:kind:{kind}', area='thing:panel')
    L.click(f'thing:kind:{kind}', frames=6)
    if k == 0:
        e.check(L.wait_mark('lesson:ghost', tries=20) is not None, 'the fire step rings its place')
        e.shot('things_ghost')
    L.tap(L.px([x, 192, L.ground(x, 192)]))
    L.done(k + 1, f'{cls} on its ring')
    got = at(cls, x, 192)
    e.check(len(got) == 1, f'one {cls} at its ring ({[t["origin"] for t in of(cls)]})')
    if got and cls != 'ambient_generic':
        dz = got[0]['origin'][2] - L.ground(x, 192)
        e.check(-2 <= dz <= 8, f'{cls} stands on the ground ({dz:.1f})')
    if cls == 'ambient_generic' and got:
        kv = dict((e.call(cmd='io', op='get', ent=got[0]['id']) or {}).get('kv') or [])
        e.check(bool(kv.get('message')), f'the sound has a sound to play ({kv.get("message")})')
        L.back_show(2, 'Новая вещь', test=lambda: len(at('ambient_generic', 0, 192)) == 1, what='the sound')
e.check(len(of('info_player_start')) == spawns0 + 1, f'one more spawn point than the new map had ({spawns0} -> {len(of("info_player_start"))})')
e.shot('things_done')
L.end_card(nxt='prefab', guide=['tool.thing'])
sys.exit(L.finish())
