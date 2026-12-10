"""Own keys in «Настройки → Клавиши», through real input.

ux_keybind.py bind   — open the settings with Ctrl+, and the «Клавиши» section; give «Копия рядом» Ctrl+Z
                       (taken: the question names «Отменить», «Отмена» leaves both as they were), then Ctrl+J
                       (free: taken at once); give «Ночь» the M of «Карта сверху» and answer «Заменить»;
                       «Как было» on both rows; Esc cancels a wait and Backspace takes a key away. Then on the
                       map: Ctrl+J copies the selected thing and Ctrl+D no longer does, the key cap on the button
                       and «Клавиши сейчас» say Ctrl+J, M turns the night on. Nothing on the page leaves its box.
ux_keybind.py again  — the editor restarted on the settings file `bind` left (ux_run.sh with UX_KEEP_SET=1):
                       the keys are still there and work; «Вернуть все как было» brings every default back, in
                       the file too.
ux_keybind.py proof  — «Найти команду» moved from Ctrl+K / F3 to F7 by real input: «Клавиши сейчас», the status
                       line, the hover hint of «Ещё», the last step of the first part of «Первые шаги» (the `ui` report
                       and the text on screen) say F7; Ctrl+K and F3 no longer open the search, F7 does.
ux_keybind.py broken — started on a settings file whose `keys` is damaged (UX_SET=set_badkeys.json): the
                       other settings are kept and every key is the default.

usage: ux_keybind.py <bind|again|proof|broken>   (env WF_PORT, WF_SHOTS, WF_TAG, WF_WINDOW; the settings file is
WF_SETTINGS or settings_run.json beside the shots folder, as ux_run.sh lays the sandbox out)
"""
import json, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from uxlib import Ed, SHOTS, centre, until

PHASE = sys.argv[1] if len(sys.argv) > 1 else 'bind'
FILE = os.environ.get('WF_SETTINGS') or os.path.join(os.path.dirname(os.path.abspath(SHOTS)), 'settings_run.json')

e = Ed()
e.wait_loaded()
# every painted text in the report: what a tooltip says is read from it
e.call(cmd='ui', lines=True)
e.settle(20)


def saved():
    try:
        return json.load(open(FILE, encoding='utf-8'))
    except (OSError, ValueError):
        return {}


def bind():
    return e.ui().get('bind') or {}


def keys(cmd):
    return (bind().get('keys') or {}).get(cmd)


def chord(*mods, key):
    e.inp(*[{'key_down': m} for m in mods], {'key': key}, *[{'key_up': m} for m in reversed(mods)], frames=6)
    e.settle(4)


def click(mark):
    r = e.reach(mark, area='settings:page') if mark.startswith('keybind:') else e.mark(mark)
    if r is None:
        return False
    e.click(centre(r), frames=6)
    return True


def fits(where):
    """Nothing written on screen runs out of its box or over another line."""
    e.settle(3)
    t = e.ui().get('texts') or {}
    cut, over = t.get('cut') or [], t.get('overlap') or []
    e.check(not cut and not over, f'{where}: no text cut or overlapping ({[c["text"] for c in cut][:4]} {[(o["a"], o["b"]) for o in over][:3]})')


def open_keys():
    if e.mark('win:settings') is None:
        chord('Control', key=',')
    e.check(until(lambda: e.mark('win:settings'), 4) is not None, 'Ctrl+, opens «Настройки»')
    click('settings:section:keys')
    e.check(until(lambda: e.mark('settings:keys_find'), 3) is not None, '«Клавиши» shows the key list')


def find(text):
    click('settings:keys_find')
    e.inp({'key_down': 'Control'}, {'key': 'A'}, {'key_up': 'Control'}, {'key': 'Backspace'}, frames=3)
    if text:
        e.inp({'text': text}, frames=6)


def nents():
    return e.call(cmd='status')['counts']['point_entities']


def night():
    return e.call(cmd='env').get('night_choice')


def select_thing():
    ids = [x['id'] for x in e.call(cmd='list', query='prop_static', limit=20)['entities']]
    e.call(cmd='select', ids=[ids[0]])
    e.settle(10)
    return ids[0]


vr = e.ui()['view_rect']

if PHASE == 'bind':
    e.call(cmd='settings', set={'simple': False, 'keys_panel': True})
    e.check(keys('sel.duplicate') == 'Ctrl+D' and keys('view.night') == 'N' and keys('view.minimap') == 'M', f'the default keys at start ({keys("sel.duplicate")}, {keys("view.night")}, {keys("view.minimap")})')
    open_keys()
    e.shot('page')
    fits('the key page')

    # a taken key asks first; «Отмена» changes nothing
    find('копия рядом')
    e.check(click('keybind:key:sel.duplicate'), 'the key of «Копия рядом» is on the page')
    e.check(until(lambda: bind().get('wait') == 'sel.duplicate', 2) and e.mark('keybind:wait') is not None, f'a click on it waits for the new key ({bind().get("wait")})')
    e.shot('wait')
    chord('Control', key='Z')
    a = until(lambda: bind().get('ask'), 2) or {}
    e.check(a.get('cmd') == 'sel.duplicate' and a.get('others') == [['Ctrl+Z', 'edit.undo']], f'Ctrl+Z is taken: the question names «Отменить» ({a})')
    ask = e.mark('keybind:ask')
    e.check(ask is not None and e.mark('keybind:replace') is not None and e.mark('keybind:cancel') is not None, 'the question is on screen with «Заменить» and «Отмена»')
    e.shot('ask_taken')
    fits('the question')
    click('keybind:cancel')
    e.check(until(lambda: not bind().get('ask'), 2) and keys('sel.duplicate') == 'Ctrl+D' and keys('edit.undo') == 'Ctrl+Z', f'«Отмена» leaves both keys ({keys("sel.duplicate")}, {keys("edit.undo")})')

    # Esc while waiting gives up, a free key is taken at once
    click('keybind:key:sel.duplicate')
    e.inp({'key': 'Escape'}, frames=6)
    e.check(until(lambda: bind().get('wait') is None, 2) and e.mark('win:settings') is not None and keys('sel.duplicate') == 'Ctrl+D', 'Esc gives the wait up and leaves the window open')
    click('keybind:key:sel.duplicate')
    chord('Control', key='J')
    e.check(until(lambda: keys('sel.duplicate') == 'Ctrl+J', 2) and not bind().get('ask'), f'Ctrl+J is free: «Копия рядом» takes it at once ({keys("sel.duplicate")})')
    e.check(until(lambda: (saved().get('keys') or {}).get('sel.duplicate') == ['Ctrl+KeyJ'], 4), f'and it is in the settings file ({saved().get("keys")})')
    e.check(e.mark('keybind:reset:sel.duplicate') is not None, 'a changed row has «Как было»')
    e.shot('taken')

    # «Заменить»: the key moves, the other command is left without it
    find('ночь')
    click('keybind:key:view.night')
    e.inp({'key': 'M'}, frames=6)
    a = until(lambda: bind().get('ask'), 2) or {}
    e.check(a.get('others') == [['M', 'view.minimap']], f'M is taken by «Карта сверху» ({a})')
    click('keybind:replace')
    e.check(until(lambda: keys('view.night') == 'M', 2) and keys('view.minimap') == '', f'«Заменить»: «Ночь» on M, «Карта сверху» without a key ({keys("view.night")}, {keys("view.minimap")!r})')

    # «Как было» row by row
    click('keybind:reset:view.night')
    e.check(until(lambda: keys('view.night') == 'N', 2), f'«Как было» puts «Ночь» back on N ({keys("view.night")})')
    find('карта сверху')
    click('keybind:reset:view.minimap')
    e.check(until(lambda: keys('view.minimap') == 'M', 2), f'and «Карта сверху» back on M ({keys("view.minimap")})')
    # Backspace takes a key away; the second time «Ночь» gets M for good
    find('ночь')
    click('keybind:key:view.night')
    e.inp({'key': 'Backspace'}, frames=6)
    e.check(until(lambda: keys('view.night') == '', 2), f'Backspace leaves «Ночь» without a key ({keys("view.night")!r})')
    click('keybind:key:view.night')
    e.inp({'key': 'M'}, frames=6)
    until(lambda: bind().get('ask'), 2)
    click('keybind:replace')
    e.check(until(lambda: keys('view.night') == 'M', 2), f'«Ночь» on M again ({keys("view.night")})')
    # a key that cannot be given says why
    click('keybind:key:view.night')
    chord('Alt', key='3')
    e.check(until(lambda: bool(bind().get('note')), 2) and keys('view.night') == 'M', f'Alt+3 is refused in words ({bind().get("note")})')
    e.shot('refused')
    find('')
    fits('the page with own keys')
    own = e.mark('keybind:own')
    e.check(own is not None, '«Свои клавиши» counts the changed ones')
    # the search field had the keyboard: a click on the section list leaves it, as a hand would
    click('settings:section:keys')
    e.inp({'key': 'Escape'}, frames=6)
    e.check(until(lambda: e.mark('win:settings') is None, 3), 'Escape closes the window')

    # on the map: the new key works, the old one does not, the caps and the panel say so
    e.call(cmd='camera', pos=[-8176, 12108, 1500], ang=[70, 90])
    e.settle(10)
    thing = select_thing()
    e.inp({'move': centre(vr)}, frames=4)
    caps = e.ui().get('key_caps') or {}
    vals = list(caps.values())
    e.check('Ctrl+J' in vals and 'Ctrl+D' not in vals, f'the key cap of the copy button says Ctrl+J ({[k for k, v in caps.items() if v in ("Ctrl+J", "Ctrl+D")]})')
    rows = [r[0] for r in (e.ui().get('keys_now') or {}).get('rows') or []]
    e.check('Ctrl+J' in rows and 'Ctrl+D' not in rows, f'«Клавиши сейчас» lists Ctrl+J, not Ctrl+D ({rows})')
    e.shot('selected')
    n0 = nents()
    chord('Control', key='D')
    e.check(nents() == n0, f'Ctrl+D no longer copies ({n0} -> {nents()})')
    chord('Control', key='J')
    e.check(until(lambda: nents() == n0 + 1, 3), f'Ctrl+J copies ({n0} -> {nents()})')
    chord('Control', key='Z')
    e.check(until(lambda: nents() == n0, 3), 'Ctrl+Z takes the copy back')
    e.call(cmd='select', ids=[], clear=True)
    e.settle(4)
    n_before = night()
    e.inp({'move': centre(vr)}, {'key': 'M'}, frames=8)
    e.check(until(lambda: night() == (not n_before), 3), f'M turns the night {"off" if n_before else "on"} ({n_before} -> {night()})')
    e.inp({'key': 'M'}, frames=8)
    e.check(until(lambda: night() == n_before, 3), 'and back')

elif PHASE == 'again':
    k = saved().get('keys') or {}
    e.check(k.get('sel.duplicate') == ['Ctrl+KeyJ'] and k.get('view.night') == ['KeyM'], f'the file still has the own keys ({k})')
    e.check(keys('sel.duplicate') == 'Ctrl+J' and keys('view.night') == 'M' and keys('view.minimap') == '', f'after the restart the editor uses them ({keys("sel.duplicate")}, {keys("view.night")}, {keys("view.minimap")!r})')
    e.call(cmd='camera', pos=[-8176, 12108, 1500], ang=[70, 90])
    e.settle(10)
    select_thing()
    e.inp({'move': centre(vr)}, frames=4)
    rows = [r[0] for r in (e.ui().get('keys_now') or {}).get('rows') or []]
    e.check('Ctrl+J' in rows, f'«Клавиши сейчас» lists Ctrl+J after the restart ({rows})')
    n0 = nents()
    chord('Control', key='J')
    e.check(until(lambda: nents() == n0 + 1, 3), f'Ctrl+J copies after the restart ({n0} -> {nents()})')
    chord('Control', key='Z')
    e.call(cmd='select', ids=[], clear=True)
    open_keys()
    e.shot('again')
    e.check(click('keybind:reset_all'), '«Вернуть все как было» is on the page')
    e.check(click('keybind:reset_all_yes'), 'it asks once more')
    e.check(until(lambda: keys('sel.duplicate') == 'Ctrl+D' and keys('view.night') == 'N' and keys('view.minimap') == 'M', 2), f'every default is back ({keys("sel.duplicate")}, {keys("view.night")}, {keys("view.minimap")})')
    e.check(until(lambda: not (saved().get('keys') or {}), 4), f'and the file has no own keys ({saved().get("keys")})')
    e.check(not bind().get('changed'), f'nothing counts as changed ({bind().get("changed")})')
    e.shot('reset_all')
    e.inp({'key': 'Escape'}, frames=6)
    select_thing()
    e.inp({'move': centre(vr)}, frames=4)
    rows = [r[0] for r in (e.ui().get('keys_now') or {}).get('rows') or []]
    vals = list((e.ui().get('key_caps') or {}).values())
    e.check('Ctrl+D' in rows and 'Ctrl+D' in vals and 'Ctrl+J' not in vals, f'the panel and the caps say Ctrl+D again ({rows})')

elif PHASE == 'proof':
    # «Найти команду» on F7 instead of Ctrl+K / F3: every place that names the key says F7 at once
    e.call(cmd='settings', set={'simple': False, 'keys_panel': True, 'hints': True})
    old = keys('view.palette') or ''
    e.check('Ctrl+K' in old, f'«Найти команду» starts on Ctrl+K ({old})')
    open_keys()
    find('найти команду')
    e.check(click('keybind:key:view.palette'), 'the key of «Найти команду» is on the page')
    until(lambda: bind().get('wait') == 'view.palette', 2)
    e.inp({'key': 'F7'}, frames=6)
    e.check(until(lambda: keys('view.palette') == 'F7', 2) and not bind().get('ask'), f'F7 is free: «Найти команду» takes it ({keys("view.palette")})')
    click('settings:section:keys')
    e.inp({'key': 'Escape'}, frames=6)
    until(lambda: e.mark('win:settings') is None, 3)
    e.call(cmd='camera', pos=[-8176, 12108, 1500], ang=[70, 90])
    e.call(cmd='select', ids=[], clear=True)
    e.inp({'move': centre(vr)}, frames=6)
    e.settle(8)

    def lines():
        return (e.ui().get('texts') or {}).get('lines') or []

    rows = [r[0] for r in (e.ui().get('keys_now') or {}).get('rows') or []]
    e.check('F7' in rows and 'Ctrl+K' not in ' '.join(rows), f'«Клавиши сейчас» lists F7 ({rows})')
    hint = e.ui().get('hint') or ''
    e.check('F7 — найти команду' in hint and 'Ctrl+K' not in hint, f'the status line names F7 ({hint})')
    # the hover hint of «Ещё» (the simple strip) names the key of the search
    e.call(cmd='settings', set={'simple': True})
    e.settle(10)
    more = until(lambda: e.mark('tool:Ещё'), 3)
    if e.check(more is not None, 'the «Ещё» tile is on the simple strip'):
        e.inp({'move': centre(more)}, {'wait': 30}, frames=6)
        time.sleep(1.0)
        e.settle(6)
        tip = [t for t in lines() if 'найти любую команду' in t]
        e.check(tip and 'F7' in tip[0] and 'Ctrl+K' not in tip[0], f'its hover hint says F7 ({tip})')
        e.shot('proof_tip')
        e.inp({'move': centre(vr)}, frames=6)
    e.call(cmd='settings', set={'simple': False})
    e.settle(10)
    # the old key does nothing, the new one opens the search
    e.inp({'move': centre(vr)}, frames=4)
    chord('Control', key='K')
    e.check(e.ui().get('palette') is None, f'Ctrl+K no longer opens the search ({e.ui().get("palette")!r})')
    e.inp({'key': 'F3'}, frames=6)
    e.check(e.ui().get('palette') is None, 'nor does F3')
    e.inp({'key': 'F7'}, frames=6)
    e.check(until(lambda: e.ui().get('palette') is not None, 2), 'F7 opens it')
    e.shot('proof_palette')
    e.inp({'key': 'Escape'}, frames=6)
    # a lesson step: the last step of the first part of «Первые шаги» names the key of the search
    e.check(click('top:lessons'), 'the top bar has «Обучение»')
    if e.check(until(lambda: e.mark('lesson:pick:basics'), 10) is not None, 'the lesson list is open'):
        click('lesson:pick:basics')
        lesson = lambda: e.ui().get('lesson') or {}
        e.check(until(lambda: lesson().get('id') == 'basics', 120), f'the lesson «Первые шаги» runs ({lesson()})')
        e.settle(20)
        for _ in range(8):
            if lesson().get('step') == 4:
                break
            n = lesson().get('step')
            click('lesson:skip')
            until(lambda: lesson().get('step') != n, 10)
        say = lesson().get('say') or ''
        e.check('F7' in say and 'Ctrl+K' not in say, f'the lesson step names F7 ({say})')
        card = [t for t in lines() if 'поиск команд' in t or 'найдёт любую команду' in t or 'ищет команды' in t]
        e.check(card and 'F7' in card[0], f'and the card on screen says so ({card})')
        e.shot('proof_lesson')
    # «Отменить» on F8 instead of Ctrl+Z: the card of «Срезать угол» says F8 brings the corner back
    e.inp({'key': 'Escape'}, frames=6)
    old = keys('edit.undo') or ''
    e.check('Ctrl+Z' in old, f'«Отменить» starts on Ctrl+Z ({old})')
    open_keys()
    find('отменить')
    e.check(click('keybind:key:edit.undo'), 'the key of «Отменить» is on the page')
    until(lambda: bind().get('wait') == 'edit.undo', 2)
    e.inp({'key': 'F8'}, frames=6)
    e.check(until(lambda: keys('edit.undo') == 'F8', 2) and not bind().get('ask'), f'F8 is free: «Отменить» takes it ({keys("edit.undo")})')
    e.inp({'key': 'Escape'}, frames=6)
    until(lambda: e.mark('win:settings') is None, 3)
    e.call(cmd='tool', name='bevel')
    e.settle(10)
    note = [t for t in lines() if 'вернёт как было' in t and 'ребро' in t]
    e.check(note and 'F8' in note[0] and 'Ctrl+Z' not in note[0], f'the «Срезать угол» card names the new undo key ({note})')
    e.shot('proof_undo_card')

elif PHASE == 'broken':
    s = saved()
    e.check(abs(s.get('fov', 0) - 80) < 0.01, f'the other settings are kept ({s.get("fov")})')
    e.check(bind().get('changed') == ['edit.undo'] and keys('sel.duplicate') == 'Ctrl+D' and keys('file.save') == 'Ctrl+S', f'the damaged entries fall back to the defaults ({bind().get("changed")})')
    e.check(keys('edit.undo') == 'Ctrl+U', f'the one good entry of it stays ({keys("edit.undo")})')

sys.exit(1 if e.done() else 0)
