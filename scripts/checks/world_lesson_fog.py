"""«Свет, огонь и свои заготовки», its fog step, by real input on a fresh lesson map (sandbox sbworldls): the step names the
tile as it is called, and counts by the map's weather, whichever way it got there: the tile after «День»,
and «Показать». usage: world_lesson_fog.py [scale]"""
import os, shutil, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import nmlib
from nmlib import Ed, check, finish
import worldlib

Ed.reveal = worldlib.Ed.reveal
Ed.click = worldlib.Ed.click
Ed.center = worldlib.Ed.center

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'lf{int(scale * 10)}'
nmlib.W = nmlib.SB + '/sbworldls'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wfworldls.exe'
shutil.rmtree(nmlib.W, ignore_errors=True)
nmlib.install_copy(os.environ.get('WF_EXE', nmlib.SB + '/worldtarget/release/rusty-hammer.exe'))
open(nmlib.W + '/settings.json', 'w').write('{"tour_done": true}')
os.makedirs(nmlib.W + '/lad/RustyHammer', exist_ok=True)
open(nmlib.W + '/lad/RustyHammer/help_seen', 'w').write('1')
FOG = 4  # «Туман» is the fifth step of the lesson, in its first part
LESSON = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'assets', 'lessons', 'objects.json')


def until(pred, timeout=10):
    t0 = time.time()
    while not pred() and time.time() - t0 < timeout:
        time.sleep(0.2)
    return pred()


def step(ed):
    return ((ed.call(cmd='ui') or {}).get('lesson') or {}).get('step')


def weather(ed):
    return ed.call(cmd='world', op='info').get('weather')


def clear_of_card(ed, when):
    rs = ed.rects()
    sw = rs.get('daylight:switch')
    hit = [k for k, r in rs.items() if k.startswith('lesson:') and sw and r[0] < sw[2] and r[2] > sw[0] and r[1] < sw[3] and r[3] > sw[1]]
    check(sw is not None and not hit, f'the light switch is clear of the lesson card ({when}): {sw} over {hit}')


import json
say = json.load(open(LESSON, encoding='utf-8'))['steps'][FOG]['say']
check('«Туман»' in say and 'утро' not in say, f'the step names the tile as it is called: {say}')

ed = Ed(tag, {'WF_SOUND_VOLUME': '0'}, args=('--start',), scale=scale)
try:
    until(lambda: ed.rect('start:lessons') is not None, 60)
    ed.click('start:lessons', frames=10)
    until(lambda: ed.rect('lesson:pick:objects') is not None, 20)
    # eight lessons do not all fit the list in a 1280×800 window: the wheel brings the tile up, as a person would
    for _ in range(20):
        r, v = ed.rect('lesson:pick:objects'), ed.rect('lesson:list')
        if r is None or v is None or (v[1] - 1 <= r[1] and r[3] <= v[3] + 1):
            break
        ed.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 2}, {'wheel': -2 if r[3] > v[3] else 2}, frames=6)
    ed.click('lesson:pick:objects', frames=10)
    until(lambda: ed.call(cmd='status').get('loaded') and step(ed) is not None, 300)
    ed.settle(20)
    check(step(ed) == 0, f'the lesson starts at step 1: {step(ed)}')
    # the steps before are other people's subject: «Пропустить» up to the fog
    for _ in range(FOG):
        n = step(ed)
        ed.click('lesson:skip', frames=8)
        until(lambda: step(ed) != n, 10)
    check(step(ed) == FOG, f'on the fog step: {step(ed) + 1 if step(ed) is not None else None}')
    ed.shot('fog_step')
    clear_of_card(ed, 'on the step')

    # by the tiles: another weather first does not count, «Туман» does
    ed.click('tab:world', frames=10)
    until(lambda: ed.rect('world:preset:day') is not None, 20)
    ed.click('world:preset:day', frames=12)
    until(lambda: weather(ed) == 'day', 10)
    time.sleep(1.5)
    check(step(ed) == FOG and weather(ed) == 'day', f'«День» does not count: step {step(ed) + 1}, weather {weather(ed)}')
    ed.shot('fog_step_day')
    ed.click('world:preset:misty_morning', frames=12)
    check(until(lambda: step(ed) == FOG + 1, 10), f'the «Туман» tile after «День» counts: step {step(ed) + 1}, weather {weather(ed)}')
    ed.shot('fog_counted_tile')

    # by «Показать»: back to the step on a day map, the button sets the fog and the step counts
    ed.click('world:preset:day', frames=12)
    until(lambda: weather(ed) == 'day', 10)
    ed.click('lesson:back', frames=8)
    check(until(lambda: step(ed) == FOG, 10), f'«Назад» to the fog step: {step(ed) + 1}')
    time.sleep(1.5)
    check(step(ed) == FOG, f'on a day map the fog step waits: step {step(ed) + 1}')
    ed.click('lesson:show', frames=12)
    check(until(lambda: step(ed) == FOG + 1, 15), f'«Показать» counts the step: step {step(ed) + 1}, weather {weather(ed)}')
    check(weather(ed) == 'misty_morning', f'«Показать» set the «Туман» tile: {weather(ed)}')
    ed.shot('fog_counted_show')
    clear_of_card(ed, 'the next step')
    st = ed.call(cmd='history').get('undo') or []
    check(any(h.get('label') == 'Мир: туман' for h in st), f'the history names the step as the tile: {[h.get("label") for h in st][-3:]}')
finally:
    ed.stop()
if not nmlib.FAILS:
    # a pass keeps only the shots and logs
    worldlib.tidy(nmlib.W)
finish()
