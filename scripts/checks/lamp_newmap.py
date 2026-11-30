"""The light tool on a map from «Новая карта», through input: kinds with pictures, the three sliders, one click
puts a lamp down and the fast game light shows it at once; window light on a wall points into the room;
«Проверка света» says why places are dark and «Осветить» lights one; save → reopen keeps the lamps.
Usage: lamp_newmap.py [scale]. Own sandbox scratchpad/sblamp, exe from WF_EXE (default lighttarget)."""
import json, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib
from nmlib import Ed, check, finish

SB = nmlib.SB
nmlib.W = SB + '/sblamp'
nmlib.SHOTS = nmlib.W + '/shots'
nmlib.MAPS = nmlib.W + '/maps'
nmlib.EXE = nmlib.W + '/bin/wflamp.exe'
built = os.environ.get('WF_EXE', SB + '/lighttarget/release/rusty-hammer.exe')

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'lamp{int(scale * 10)}'
W = nmlib.W
shutil.rmtree(nmlib.MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
if os.path.exists(W + '/settings.json'):
    os.remove(W + '/settings.json')
nmlib.install_copy(built)
os.makedirs(W, exist_ok=True)
json.dump({'tour_done': True}, open(W + '/settings.json', 'w', encoding='utf-8'))
ed = Ed(tag, scale=scale)


def st():
    return ed.call(cmd='status')


def lights():
    r = ed.call(cmd='list', query='light', limit=500)
    return [x for x in r.get('entities', []) if x['class'] in ('light', 'light_spot')]


def light_tool():
    ed.click('group:light', frames=6)
    ed.click('tool:Поставить', frames=6)
    check(ed.ui().get('tool') == 'Light', f'light tool on: {ed.ui().get("tool")}')


def view_mid(dx=0.0, dy=0.0):
    v = ed.ui()['view_rect']
    return [(v[0] + v[2]) / 2 + dx, (v[1] + v[3]) / 2 + dy]


def wait(cond, limit=120, step=0.5):
    t0 = time.time()
    while time.time() - t0 < limit:
        v = cond()
        if v:
            return v
        time.sleep(step)
    return None


def kv_of(text, origin_hint):
    """Keyvalues of the light entity in a VMF nearest the Source point."""
    best = None
    for m in re.finditer(r'entity\s*\{(.*?)\n\}', text, re.S):
        body = m.group(1)
        kv = dict(re.findall(r'"([^"]+)" "([^"]*)"', body))
        if kv.get('classname') not in ('light', 'light_spot'):
            continue
        o = [float(x) for x in kv.get('origin', '0 0 0').split()]
        d = sum((a - b) ** 2 for a, b in zip(o, origin_hint))
        if best is None or d < best[0]:
            best = (d, kv)
    return best and best[1]


try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:name')
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'Фонари'}, frames=4)
    ed.click('newmap:size:small')
    ed.click('newmap:time:night')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    time.sleep(2)
    path = ed.app().get('map')
    check(bool(path), f'map open: {path}')
    # «Как пользоваться» opens by itself on a first start
    ed.key('Escape')
    ed.call(cmd='camera', pos=[0, -900, 500], ang=[30, 90])
    ed.settle(10)
    n0 = len(lights())

    # the tool and its card
    light_tool()
    kinds = ['lantern', 'torch', 'window', 'street']
    check(all(ed.rect(f'lamp:kind:{k}') for k in kinds), 'four kinds with pictures in the card')
    check(all(ed.rect(f'lamp:{k}') for k in ('power', 'warmth', 'reach')), 'sliders: brightness, warmth, reach')
    print(ed.shot('card'))

    # 1. one click: a torch, and the fast view switches on by itself
    ed.click('lamp:kind:torch')
    mode0 = st()['light']['mode']
    ed.click_at(*view_mid(0, 200), frames=8)
    l1 = wait(lambda: (lambda x: x if len(x) == n0 + 1 else None)(lights()), 10)
    check(l1 is not None, f'one click puts one light down: {n0} -> {len(lights())}')
    lm = st()['light']
    check(lm['mode'] != mode0 and 'быстр' in lm['mode'].lower(), f'view switched from «{mode0}» to «{lm["mode"]}»')
    wait(lambda: not st()['light'].get('busy'), 30)
    time.sleep(1.0)
    print(ed.shot('torch_fast'))

    # 2. sliders change what the next click puts down: longest reach, cold colour
    ed.click('lamp:kind:street')
    # the rail is the slider's first 100 points; its right end is the longest reach
    r = ed.rect('lamp:reach')
    ed.inp({'move': [r[0] + 100 * scale - 2, (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=4)
    r = ed.rect('lamp:warmth')
    ed.inp({'move': [r[0] + 4, (r[1] + r[3]) / 2]}, {'wait': 2}, {'click': 'left'}, frames=4)
    ed.click_at(*view_mid(-220, 260), frames=8)
    check(wait(lambda: len(lights()) == n0 + 2, 10), f'street lamp put down: {len(lights())}')
    time.sleep(1.0)
    print(ed.shot('street'))

    # 3. window light on a wall: one wall from the build tool, click its face from the room side
    ed.key('Escape')
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.call(cmd='house', op='settings', plinth=False)
    a, b = ed.call(cmd='house', op='screen', pts=[[-200, -450, 0], [200, -450, 0]])['px']
    ed.inp({'move': a}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': b, 'frames': 16}}, {'wait': 2}, {'release': 'left'}, frames=6)
    walls = [x for x in ed.call(cmd='house', op='info')['parts'] if x['kind'] == 'wall']
    check(len(walls) == 1, f'a wall to hang the window light on: {len(walls)}')
    ed.key('Escape')
    ed.key('Escape')
    ed.call(cmd='camera', pos=[0, -900, 90], ang=[0, 90])
    ed.settle(10)
    light_tool()
    ed.click('lamp:kind:window')
    ed.click_at(*view_mid(0, -60), frames=8)
    spots = wait(lambda: (lambda x: x if len(x) == n0 + 3 else None)(lights()), 10)
    check(spots is not None and any(x['class'] == 'light_spot' for x in spots), f'window light is a spot: {[x["class"] for x in (spots or [])]}')
    print(ed.shot('window'))

    # 4. «Проверка света»: plain reasons and «Осветить»
    ed.key('Escape')
    ed.call(cmd='camera', pos=[0, -2500, 1200], ang=[35, 90])
    ed.settle(6)
    moon = [x for x in ed.call(cmd='list', query='light_environment', limit=5)['entities'] if x['class'] == 'light_environment']
    ed.call(cmd='set', ids=[moon[0]['id']], kv={'_light': '40 45 60 5', '_ambient': '20 22 30 3'})
    ed.settle(30)
    ed.click('light:check', frames=8)
    ed.click('light:dark', frames=8)
    d = wait(lambda: (lambda c: c.get('dark') if not c.get('dark_busy') else None)(st()['light_check']), 300)
    whys = [s.get('why') for s in (d or {}).get('spots', [])]
    check(d and any(whys), f'dark places explained: {whys[:2]}')
    print(ed.shot('dark_why'))
    before = len(lights())
    if ed.rect('light:fix:0'):
        ed.click('light:fix:0', frames=8)
    check(wait(lambda: len(lights()) == before + 1, 10), f'«Осветить» puts a lamp there: {before} -> {len(lights())}')
    ed.click('light:check', frames=6)

    # 5. save, reopen, same lamps with their keys
    want = {x['id']: x for x in lights()}
    ed.call(cmd='save')
    text = open(path, encoding='utf-8').read()
    spot = [x for x in want.values() if x['class'] == 'light_spot']
    kv = kv_of(text, spot[0]['origin']) if spot else None
    check(kv and kv.get('_hardfalloff') == '1' and kv.get('pitch') == '-35' and kv.get('_cone') == '65', f'window light keys in the file: {kv}')
    street = [x for x in want.values() if x['class'] == 'light' and x['origin'][2] > 100]
    skv = kv_of(text, street[0]['origin']) if street else None
    check(skv and skv.get('_zero_percent_distance') == '1575' and skv['_light'].split()[2] > skv['_light'].split()[0], f'street lamp with 30 m reach and a cold colour: {skv and (skv["_light"], skv["_zero_percent_distance"])}')
    ed.call(cmd='open', path=path, force=True)
    ed.wait_loaded()
    time.sleep(1)
    got = lights()
    check(len(got) == len(want), f'reopened: {len(got)} lights, saved {len(want)}')
finally:
    ed.stop()
finish()
