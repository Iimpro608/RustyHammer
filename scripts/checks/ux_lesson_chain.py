"""Lessons one after another on one learning map, by real input: «Обучение» → «Первые шаги», every step by its
«Показать» («Понятно» on a step that only tells), then «Дальше» on the end card, three lessons in all.

Asserted: the map and the tabs stay the same (no new map, no new tab); each next lesson works at a place of its
own, clear of what the earlier ones built; every block and thing of the earlier lessons is still there,
unchanged; saved, the map opens again with all of it.

usage: ux_lesson_chain.py   (editor started with --start; env WF_PORT, WF_SHOTS, WF_TAG)
"""
import re
import sys
import time
sys.path.insert(0, __file__.rsplit('/', 1)[0].rsplit('\\', 1)[0])
from lessonlib import Lesson

CHAIN = ['basics', 'home', 'blockwork']


def blocks(path):
    """Solids and entities of a saved map by id: the solid's text, the entity's class and origin."""
    text = open(path, encoding='utf-8', errors='replace').read()
    out, stack, cur = {}, [], None
    lines = text.splitlines()
    for i, ln in enumerate(lines):
        s = ln.strip()
        if s == '{':
            name = lines[i - 1].strip() if i else ''
            stack.append([name, None, []])
            continue
        if s == '}':
            name, ident, body = stack.pop()
            if name in ('solid', 'entity') and ident is not None:
                key = f'{name}:{ident}'
                if name == 'solid':
                    out[key] = '\n'.join(body)
                else:
                    cls = re.search(r'"classname" "([^"]*)"', '\n'.join(body))
                    org = re.search(r'"origin" "([^"]*)"', '\n'.join(body))
                    out[key] = f'{cls and cls.group(1)} {org and org.group(1)}'
            if stack:
                stack[-1][2].extend(body if name != 'editor' else [])
            continue
        if stack:
            m = re.match(r'"id" "(\d+)"', s)
            if m and stack[-1][1] is None and stack[-1][0] in ('solid', 'entity'):
                stack[-1][1] = m.group(1)
            elif not m:
                stack[-1][2].append(s)
    return out


L = Lesson(CHAIN[0])
e = L.e


def save():
    # a pile still falling holds the map's requests: wait it out
    end = time.time() + 30
    while time.time() < end and (e.call(cmd='drop', op='status') or {}).get('active'):
        time.sleep(0.5)
    e.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    end = time.time() + 20
    while time.time() < end and (e.call(cmd='status') or {}).get('unsaved'):
        time.sleep(0.3)
    if (e.call(cmd='status') or {}).get('unsaved'):
        print('Ctrl+S left the map unsaved:', e.try_call(cmd='save'), flush=True)
    end = time.time() + 20
    while time.time() < end and (e.call(cmd='status') or {}).get('unsaved'):
        time.sleep(0.3)
    e.check(not (e.call(cmd='status') or {}).get('unsaved'), 'the map is saved')


def walk(lid):
    """Every step by «Показать», «Понятно» on a step that only tells; a step with neither is skipped."""
    of = L.lesson().get('of') or 0
    stuck = []
    for k in range(of):
        ls = L.lesson()
        if not ls:
            break
        if (ls.get('step') or 0) > k:
            continue
        if L.wait_mark('lesson:show', tries=5):
            L.click('lesson:show', frames=10)
        elif L.wait_mark('lesson:ack', tries=5):
            L.click('lesson:ack', frames=10)
        else:
            L.click('lesson:skip', frames=10)
        if not L.wait_step(lambda ls: not ls or (ls.get('step') or 0) > k, 30):
            stuck.append(k + 1)
            e.shot(f'chain_{lid}_stuck_{k + 1}')
            L.click('lesson:skip', frames=10)
            L.wait_step(lambda ls: not ls or (ls.get('step') or 0) > k, 10)
    e.check(not stuck, f'{lid}: every step counts itself after «Показать» (stuck {stuck})')
    L.wait_mark('lesson:end', tries=60)
    e.check((e.ui() or {}).get('lesson_end') == lid, f'{lid}: the end card is up ({(e.ui() or {}).get("lesson_end")})')


L.start()
st = e.call(cmd='status')
f0 = st.get('file')
tabs0 = [t.get('path') for t in e.call(cmd='tabs', op='state')['tabs']]
print('map', f0, 'tabs', tabs0, flush=True)
before, places = {}, []
for n, lid in enumerate(CHAIN):
    if n:
        e.check(L.click('lesson:next', frames=10), f'the end card of {CHAIN[n - 1]} offers «Дальше»')
        L.wait_running(lid)
        # a first step that only opens a group the last lesson left open counts itself at once
        e.check(L.lesson().get('id') == lid and (L.lesson().get('step') or 0) <= 1, f'{lid} starts at its beginning ({L.lesson()})')
    at = L.lesson().get('at') or [0, 0]
    places.append(at)
    st = e.call(cmd='status')
    tabs = [t.get('path') for t in e.call(cmd='tabs', op='state')['tabs']]
    e.check(st.get('file') == f0, f'{lid} runs on the same map ({f0} -> {st.get("file")})')
    e.check(tabs == tabs0, f'{lid}: no tab is added or lost ({tabs0} -> {tabs})')
    if n:
        e.check(at not in places[:-1], f'{lid} works at a place of its own ({at}, earlier {places[:-1]})')
        e.shot(f'chain_{lid}_start')
        save()
        now = blocks(f0)
        lost = [k for k in before if k not in now]
        moved = [k for k in before if k in now and now[k] != before[k]]
        e.check(not lost, f'{lid}: nothing of the earlier lessons is gone ({len(lost)} of {len(before)}: {lost[:5]})')
        e.check(not moved, f'{lid}: what the earlier lessons built stays as it was ({len(moved)}: {moved[:5]})')
    print(f'{lid}: at {at}', flush=True)
    walk(lid)
    save()
    before = blocks(f0)
    print(f'{lid}: {len(before)} blocks and things on the map', flush=True)
e.shot('chain_end')
# saved and opened again: all of it comes back
e.call(cmd='open', path=f0, force=True)
time.sleep(1)
e.wait_loaded()
e.settle(30)
e.check(e.call(cmd='status').get('file') == f0, 'the map opens again')
save()
again = blocks(f0)
e.check(set(again) >= set(before) and all(again[k] == before[k] for k in before), f'opened again, everything is there ({len(before)} -> {len(again)})')
e.call(cmd='camera', pos=[0, -3200, 2600], ang=[40, 90])
e.settle(30)
e.shot('chain_reopened')
sys.exit(L.finish())
