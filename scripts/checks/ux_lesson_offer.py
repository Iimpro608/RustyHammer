"""The first time a tool a lesson teaches is taken, «Показать, как этим пользоваться?» comes up once, at the corner
of the view: it goes when the tool is put down and does not come back for that lesson's tools; «Показать»
starts the lesson on its own map and leaves the work map as it was; «Больше не предлагать» turns the offers off
for good (saved in the settings, switchable in «Настройки»). «Справочник» (F1) links a tool's card to its lesson.

usage: ux_lesson_offer.py   (editor on the work map, settings with lesson_offers on and tour_done; env WF_PORT,
WF_SHOTS, WF_TAG)
"""
import json, os, sys, time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson
from uxlib import until

L = Lesson('offer')
e = L.e
e.wait_loaded()
e.settle(20)


def offer():
    return (e.ui() or {}).get('lesson_offer')


def settings():
    p = os.path.join(os.path.dirname(os.environ.get('WF_SHOTS', '.').rstrip('/\\')), 'settings_run.json')
    try:
        return json.load(open(p, encoding='utf-8-sig'))
    except (OSError, ValueError):
        return {}


e.check(offer() is None, f'nothing is offered on a plain start ({offer()})')
work = e.call(cmd='status').get('file')

L.click('group:build')
L.click('tool:Стена')
e.check(until(lambda: offer() == 'home', 5), f'taking «Стена» the first time offers the lesson about building ({offer()})')
e.check(all(L.rects().get(m) for m in ('lesson:offer', 'lesson:offer:yes', 'lesson:offer:no', 'lesson:offer:never')), 'the offer has «Показать», «Не сейчас» and «Больше не предлагать»')
e.shot('offer_build')
L.click('tool:Комната')
e.check(until(lambda: offer() is None, 5), 'putting «Стена» down puts the offer away')
e.check(offer() is None, 'another tool of the same lesson does not offer it again')
L.click('tool:Стена')
e.settle(20)
e.check(offer() is None, '«Стена» again: no offer the second time')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)

L.click('group:things')
L.click('tool:Поставить')
e.check(until(lambda: offer() == 'basics', 5), f'«Поставить» offers «Первые шаги», where it is taught ({offer()})')
L.click('lesson:offer:yes', frames=10)
L.wait_running('basics')
st = e.call(cmd='status')
e.check(L.lesson().get('id') == 'basics' and L.lesson().get('step') == 0, f'«Показать» starts the lesson ({L.lesson()})')
e.check(st.get('file') != work, f'on its own map, not the work map ({st.get("file")})')
e.shot('offer_lesson')
practice = st.get('file')
L.click('lesson:stop', frames=10)
# «Закончить»: the practice map closes and the work map takes the window again, by the editor's state
same = lambda a, b: os.path.normcase(os.path.abspath(str(a))) == os.path.normcase(os.path.abspath(str(b)))
e.check(until(lambda: (lambda s: s.get('loaded') and same(s.get('file'), work))(e.call(cmd='status')), 60), f'«Закончить» brings the work map back ({e.call(cmd="status").get("file")})')
e.settle(20)
tabs = [t['path'] for t in (e.call(cmd='tabs', op='state') or {}).get('tabs', [])]
e.check(not any(same(p, practice) for p in tabs) and any(same(p, work) for p in tabs), f'the practice map is not left as a tab ({tabs})')
e.shot('offer_back_to_work')

L.click('group:ground')
L.click('tool:Лепить')
e.check(until(lambda: offer() == 'land', 5), f'«Лепить» offers the ground lesson ({offer()})')
L.click('lesson:offer:never', frames=10)
e.check(until(lambda: offer() is None, 5), '«Больше не предлагать» puts it away')
e.check(until(lambda: settings().get('lesson_offers') is False, 5), f'and turns the offers off in the settings ({settings().get("lesson_offers")})')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
L.click('group:build')
if not L.wait_mark('tool:Грани', tries=5) and L.rects().get('group:more:build'):
    L.click('group:more:build', frames=6)
L.click('tool:Грани')
e.settle(20)
e.check(offer() is None, 'after that «Грани», never taken before, offers nothing')
e.inp({'key': 'Escape'}, {'key': 'Escape'}, frames=4)
L.click('top:settings', frames=10)
L.click('settings:section:hints', frames=6)
e.check(L.wait_mark('set:lesson_offers', tries=20) is not None, '«Настройки» have «Предлагать уроки»')
e.shot('offer_settings')
e.inp({'key': 'Escape'}, frames=6)

# «Справочник» → the card of «Грани» → «Урок»
e.inp({'key': 'F1'}, frames=10)
e.inp({'text': 'Грани'}, frames=10)
e.check(L.wait_mark('guide:lesson:tool.faces', tries=20) is not None, 'the «Справочник» card of «Грани» links to its lesson')
e.shot('offer_guide_link')
L.click('guide:lesson:tool.faces', frames=10)
L.wait_running('forms')
e.check(L.lesson().get('id') == 'forms' and not (e.ui() or {}).get('help'), f'it starts the lesson and «Справочник» closes ({L.lesson()})')
sys.exit(L.finish())
