"""«Настройки» in sections, through real input and the rects of the `ui` report.

- the window opens on Ctrl+, and lists its sections at the left; every section is visited and shot;
- every field of `pub struct Settings` (read from src/settings.rs) that is a setting, not inner state, has its
  row `settings:row:<field>` in exactly one section, so a new field without a place fails here;
- nothing of a row sticks out of the page or the window, the window fits the editor window, and only the key
  list scrolls more than a little;
- a click on «Клавиши на кнопках» reaches the saved settings file;
- the search finds a setting by a word, with its section beside it, and nothing that does not match;
- «Сбросить раздел» puts changed values back, in the file too;
- «Показать все подсказки снова» clears what was offered and read;
- Escape closes the window.

usage: ux_settings.py   (env WF_PORT, WF_SHOTS, WF_TAG; the settings file is WF_SETTINGS or settings_run.json
beside the shots folder, as ux_run.sh lays the sandbox out)
"""
import json, os, re, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, SHOTS, centre, until, new_map

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, '..', '..', 'src', 'settings.rs')
FILE = os.environ.get('WF_SETTINGS') or os.path.join(os.path.dirname(os.path.abspath(SHOTS)), 'settings_run.json')
# state kept in Settings that no one sets by hand
INTERNAL = {'preset_auto', 'tour_done', 'lessons', 'lessons_offered', 'pinned', 'problems_ignored_kinds', 'problems_ignored', 'daylight_hint_seen'}
TOL = 1.5


def fields():
    t = open(SRC, encoding='utf-8').read()
    body = t[t.index('pub struct Settings {'):]
    body = body[:body.index('\n}')]
    return re.findall(r'^\s*pub (\w+):', body, re.M)


def saved():
    try:
        return json.load(open(FILE, encoding='utf-8'))
    except (OSError, ValueError):
        return {}


e = Ed()
e.wait_loaded()
new_map(e, 'settings')
e.settle(20)


def rects():
    e.settle(3)
    return (e.ui() or {}).get('rects', {})


def inside(r, box, tol=TOL):
    return box[0] - tol <= r[0] and r[2] <= box[2] + tol and box[1] - tol <= r[1] and r[3] <= box[3] + tol


def click(mark, frames=6):
    r = e.mark(mark)
    if r is None:
        return False
    e.click(centre(r), frames=frames)
    return True


# ---------------------------------------------------------------- open
e.inp({'key_down': 'Control'}, {'key': ','}, {'key_up': 'Control'}, frames=8)
w = until(lambda: e.mark('win:settings'), 5)
e.check(w is not None, f'Ctrl+, opens «Настройки» ({w})')
# the editor window is the size the run asked for
size = [int(v) for v in os.environ.get('WF_WINDOW', '1280x800').split('x')]
if e.check(w is not None, 'the settings window has a rect'):
    e.check(w[0] >= -TOL and w[1] >= -TOL and w[2] <= size[0] + TOL and w[3] <= size[1] + TOL, f'the window fits the editor window {size}: {w}')

rs = rects()
secs = [k.split(':', 2)[2] for k in rs if k.startswith('settings:section:')]
e.check(len(secs) >= 6, f'the sections are listed at the left: {secs}')
e.check(rs.get('settings:search') is not None, 'the search field is at the top')

# ---------------------------------------------------------------- every section, every row
where = {}
for code in secs:
    click(f'settings:section:{code}')
    rs = rects()
    page, win = rs.get('settings:page'), rs.get('win:settings')
    e.shot(f'section_{code}')
    if not e.check(page is not None and win is not None, f'«{code}»: the page is shown ({page})'):
        continue
    e.check(inside(page, win), f'«{code}»: the page is inside the window ({page} in {win})')
    rows = {k.split(':', 2)[2]: v for k, v in rs.items() if k.startswith('settings:row:')}
    for f, r in rows.items():
        where.setdefault(f, []).append(code)
    # rows and their parts must keep to the page sideways; marks are not clipped, so a row below the fold
    # still tells where it would stand
    over = [f for f, r in rows.items() if r[0] < page[0] - TOL or r[2] > page[2] + TOL]
    parts = [k for k, v in rs.items() if k.startswith(('prop:label:', 'prop:value:', 'set:', 'settings:shadow_keep', 'settings:key_caps')) and (v[0] < page[0] - TOL or v[2] > page[2] + TOL) and v[1] < page[3] and v[3] > page[1]]
    e.check(not over and not parts, f'«{code}»: no row or part of one sticks out of the page sideways (rows {over}, parts {parts})')
    low = max((r[3] for r in rows.values()), default=page[1])
    if code != 'keys':
        e.check(low <= page[3] + 60, f'«{code}»: the page scrolls at most a little: last row ends at {low:.0f}, page at {page[3]:.0f}')
    print(f'     «{code}»: {len(rows)} rows, {"scrolls" if rs.get("settings:page:more") else "fits"}')

user = [f for f in fields() if f not in INTERNAL]
missing = [f for f in user if f not in where]
twice = {f: c for f, c in where.items() if len(c) > 1}
e.check(len(user) > 20 and not missing, f'every setting has a row in some section ({len(user)} settings, missing {missing})')
e.check(not twice, f'no setting stands in two sections ({twice})')
stray = [f for f in where if f not in user]
e.check(not stray, f'no row is for inner state or an unknown field ({stray})')

# the old marks other checks use
click('settings:section:picture')
e.check(until(lambda: e.mark('settings:speed'), 3) is not None and e.mark('settings:scroll') is not None, '«Картинка» has the speed line, the page its scroll mark')

# ---------------------------------------------------------------- a click reaches the file
click('settings:section:hints')
before = saved().get('key_caps', True)
e.check(click('settings:key_caps'), 'the «Клавиши на кнопках» switch is on «Подсказки и обучение»')
e.check(until(lambda: saved().get('key_caps') is (not before), 5), f'one click writes key_caps {not before} into {os.path.basename(FILE)} ({saved().get("key_caps")})')
e.check(e.mark('set:lesson_offers') is not None, '«Предлагать уроки» is on the same page')
e.shot('hints_changed')

# ---------------------------------------------------------------- «Сбросить раздел»
click('settings:reset')
e.check(until(lambda: saved().get('key_caps') is True, 5), f'«Сбросить раздел» puts key_caps back ({saved().get("key_caps")})')
click('settings:section:camera')
e.check(click('set:invert_y'), 'the «Обратный взгляд мышью» switch is on «Камера и мышь»')
e.check(until(lambda: saved().get('invert_y') is True, 5), f'and turns invert_y on ({saved().get("invert_y")})')
fov = rects().get('set:fov')
if e.check(fov is not None, 'the field of view slider is on «Камера и мышь»'):
    # the slider's track is the left part; its number box is at the end
    a = [fov[0] + 30, (fov[1] + fov[3]) / 2]
    e.drag(a, [fov[0] + 120, a[1]])
    e.check(until(lambda: abs(saved().get('fov', 62) - 62) > 1, 5), f'dragging the slider changes fov ({saved().get("fov")})')
e.shot('camera_changed')
click('settings:reset')
e.check(until(lambda: saved().get('invert_y') is False and abs(saved().get('fov', 0) - 62) < 0.01, 5), f'«Сбросить раздел» puts both back ({saved().get("invert_y")}, {saved().get("fov")})')

# ---------------------------------------------------------------- search
click('settings:search')
e.inp({'text': 'тени'}, frames=6)
rs = rects()
page = rs.get('settings:page')
hit = rs.get('settings:row:shadow_auto_cut')
e.check(hit is not None and page is not None and inside(hit, page), f'«тени» finds «Убавлять тени, если тяжело» in sight ({hit} in {page})')
e.check(rs.get('settings:hit_section:picture') is not None, 'with its section «Картинка» beside it')
other = [k for k in rs if k.startswith('settings:row:') and k not in ('settings:row:shadow_auto_cut', 'settings:row:preset')]
e.check(not other, f'and nothing that does not match ({other})')
e.shot('search_shadows')
e.inp({'key_down': 'Control'}, {'key': 'A'}, {'key_up': 'Control'}, {'key': 'Backspace'}, frames=4)
e.inp({'text': 'мышь'}, frames=6)
rs = rects()
e.check(rs.get('settings:row:mouse_sens') is not None and rs.get('settings:hit_section:camera') is not None, '«мышь» finds the mouse sensitivity under «Камера и мышь»')
e.shot('search_mouse')
e.inp({'key_down': 'Control'}, {'key': 'A'}, {'key_up': 'Control'}, {'key': 'Backspace'}, frames=4)
e.inp({'text': 'щщщ'}, frames=6)
e.check(e.mark('settings:nothing') is not None, 'a word nothing has says so')
click('settings:section:general')
rs = rects()
e.check(rs.get('settings:row:ui_scale') is not None and rs.get('settings:nothing') is None, 'a click on a section leaves the search for that page')

# ---------------------------------------------------------------- keys
click('settings:section:keys')
e.check(e.mark('settings:row:hotkeys') is not None and e.mark('settings:keys_note') is not None, '«Клавиши»: the set of keys and a line on how to give a command an own key')
click('settings:keys_find')
e.inp({'text': 'Ctrl+S'}, frames=6)
rs = rects()
e.check(rs.get('settings_keys:key:Сохранить карту') is not None and rs.get('settings_keys:key:Инструмент «Выбор»') is None, '«Ctrl+S» in the key filter keeps «Сохранить карту» and drops «Выбор»')
e.shot('keys_find')
e.inp({'key_down': 'Control'}, {'key': 'A'}, {'key_up': 'Control'}, {'key': 'Backspace'}, frames=4)

# ---------------------------------------------------------------- show all hints again
e.call(cmd='settings', set={'lessons_offered': ['tool.scatter'], 'daylight_hint_seen': True})
e.settle(4)
click('settings:section:hints')
e.check(click('settings:hints_again'), '«Показать все подсказки снова» is on «Подсказки и обучение»')
e.check(until(lambda: saved().get('lessons_offered') == [] and saved().get('daylight_hint_seen') is False, 5), f'it clears what was offered and read ({saved().get("lessons_offered")}, {saved().get("daylight_hint_seen")})')
e.check(e.mark('settings:hints_again_done') is not None, 'and says it is done')
e.shot('hints_again')

# ---------------------------------------------------------------- close
e.inp({'key': 'Escape'}, frames=6)
e.check(until(lambda: e.mark('win:settings') is None, 3), 'Escape closes the window')
sys.exit(1 if e.done() else 0)
