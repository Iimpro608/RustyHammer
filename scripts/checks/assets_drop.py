"""«Уронить» by hand at scale 1.0: a drum, a crate over a step and a drum over a plank 4 units thin, chosen by
clicks with a model that has no collision shape, fall by «Уронить» on the card. They rest on what is under them
(nearest contact within a unit, none sunk into another or into a block), the drum stays on the thin plank, the
shapeless model goes straight down; one Ctrl+Z puts all back; the same drop again gives the same numbers; Esc
in the middle of a fall leaves everything where it was; a drum dropped outside the walls comes back with a
plain message; «Набросать» 30 drums settles within bounded time with nothing sunk in; save, reopen keeps it.
While a pile falls, Ctrl+Z, Delete and a click in the view are refused with a plain line and the history stays as
it was; Esc then takes the copies out by their own step. A drum dropped over a lake sinks to its bed; a drum over a
standing model without a collision shape lands on that model's box; opening another map in the middle of a fall
leaves the things of the same numbers on the new map where its file puts them. A drag held when a fall starts
goes back and its release moves nothing; the window's close button during a pile takes the copies out and closes
without asking, the file untouched.
Usage: assets_drop.py [scale]"""
import os, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'drop_{str(scale).replace(".", "")}'
install_copy()
DRUM = 'models/props_c17/oildrum001.mdl'
CRATE = 'models/props_junk/wood_crate001a.mdl'
NOSHAPE = 'models/editor/playerstart.mdl'
COUCH = 'models/props_c17/furniturecouch001a.mdl'
PLANK_Z = 96



def said(ed):
    """What the editor says now: the toast, or the note by the pointer (a refusal said there is not toasted again)."""
    u = ed.call(cmd='ui')
    return ' · '.join(t for t in (u.get('toast') or '', (u.get('mode_note') or {}).get('text') or '') if t)


def into_view(ed, name):
    """The card is longer than the panel: scrolled until `name` is in sight."""
    r = ed.wait_rect(name)
    for _ in range(30):
        v = ed.rect('card:view')
        if v is None or (v[1] - 1 <= r[1] and r[3] <= v[3] + 1):
            break
        ed.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 2}, {'wheel': -2 if r[3] > v[3] else 2}, frames=4)
        r = ed.rect(name) or r
    return r

def prop(eid, cls, model, origin, angles):
    return (f'entity\n{{\n\t"id" "{eid}"\n\t"classname" "{cls}"\n\t"model" "{model}"\n\t"angles" "{angles}"\n\t"spawnflags" "0"\n'
            f'\t"origin" "{origin[0]} {origin[1]} {origin[2]}"\n}}\n')


def detail(eid, solid):
    return f'entity\n{{\n\t"id" "{eid}"\n\t"classname" "func_detail"\n{solid}}}\n'


EXTRA = (detail(950, box(300, 100, 0, 400, 200, 32, WALL, 96)) + detail(951, box(100, 300, PLANK_Z - 4, 228, 428, PLANK_Z, WALL, 97))
         + prop(900, 'prop_physics', DRUM, (120, 120, 100), '20 30 10') + prop(901, 'prop_physics', CRATE, (350, 150, 140), '0 15 30')
         + prop(902, 'prop_physics', DRUM, (164, 364, 200), '5 0 0') + prop(903, 'prop_static', NOSHAPE, (420, 400, 80), '0 0 0')
         + prop(904, 'prop_physics', DRUM, (620, 256, 100), '0 0 0') + prop(905, 'prop_static', COUCH, (430, 300, 0), '0 0 0')
         + prop(906, 'prop_physics', DRUM, (295, 460, 120), '0 0 0') + prop(907, 'prop_static', NOSHAPE, (60, 420, 0), '0 0 0')
         + prop(908, 'prop_physics', DRUM, (60, 420, 170), '0 0 0'))
LAKE = (250, 420, 0, 340, 500, 40)
FALL = [900, 901, 902, 903]


def place_of(ed, ids):
    kv = {i: dict(ed.call(cmd='io', op='get', ent=i)['kv']) for i in ids}
    return {i: (k.get('origin'), k.get('angles')) for i, k in kv.items()}


def nums(p):
    return [float(x) for x in (p[0] + ' ' + p[1]).split()]


def same(a, b, tol=0.011):
    return all(abs(x - y) <= tol for i in a for x, y in zip(nums(a[i]), nums(b[i])))


def drop_done(ed, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        s = ed.call(cmd='drop', op='status')
        if not s.get('active') and s.get('last'):
            return s['last'], time.time() - t0
        time.sleep(0.1)
    check(False, 'the drop ends')
    return {}, timeout


def center_px(ed, i):
    e = [x for x in ed.call(cmd='list', limit=500)['entities'] if x['id'] == i][0]
    b = e.get('box') or [e['origin'], e['origin']]
    c = [(b[0][k] + b[1][k]) / 2 for k in range(3)]
    return ed.call(cmd='house', op='screen', pts=[c])['px'][0]


def choose(ed, ids):
    ed.key('Escape', frames=3)
    ed.key('Escape', frames=3)
    for n, i in enumerate(ids):
        p = center_px(ed, i)
        ev = [{'move': p}, {'wait': 3}] + ([{'key_down': 'Shift'}, {'click': 'left'}, {'key_up': 'Shift'}] if n else [{'click': 'left'}])
        ed.inp(*ev, frames=6)
    got = sorted(x['id'] for x in ed.call(cmd='list', limit=500)['entities'] if x.get('selected'))
    check(got == sorted(ids), f'chosen by clicks: {got}')
    return got


def press_drop(ed):
    ed.call(cmd='ui', panel='props')
    ed.settle(6)
    ed.wait_rect('card:Уронить')
    ed.click('card:Уронить', frames=2)


def resting(last, what):
    each = {b['id']: b for b in last.get('bodies', [])}
    for i, b in each.items():
        check(b.get('touch') is not None and abs(b['touch']) < 1.0, f'{what}: {i} rests on what is under it: nearest contact {b.get("touch")}')
    check(last.get('deepest', 99) < 1.0, f'{what}: nothing sunk into a block or another thing: deepest {last.get("deepest"):.3f}')
    return each




def with_lake(path):
    """The map with a pool of water standing on the floor, as a world brush."""
    text = open(path, encoding='utf-8').read()
    at = text.index('}\nentity\n{\n\t"id" "100"')
    text = text[:at] + box(*LAKE, 'NATURE/WATER_WASTELAND002A', 98) + text[at:]
    open(path, 'w', encoding='utf-8', newline='\r\n').write(text)
    return path


vmf = with_lake(make_map('rhdrop', EXTRA, roof=False))
vmf2 = make_map('rhdrop2', EXTRA, roof=False)
ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ed.call(cmd='camera', pos=[300, 256, 1300], ang=[89.9, 90])
    ed.settle(10)
    start = place_of(ed, FALL + [904, 906, 908])
    # the shapes from the .phy files lie where the drawn models are, along every axis
    for i in (900, 901, 905):
        s = ed.call(cmd='drop', op='shape', ent=i)
        h, d = s.get('hull'), s.get('drawn')
        ok = bool(h and d)
        if ok:
            for k in range(3):
                he, de = h['hi'][k] - h['lo'][k], d['hi'][k] - d['lo'][k]
                hc, dc = (h['hi'][k] + h['lo'][k]) / 2, (d['hi'][k] + d['lo'][k]) / 2
                ok = ok and 0.75 < he / de < 1.15 and abs(hc - dc) < 0.15 * de
        check(ok, f'{s.get("model")}: the collision shape covers the drawn model: shape {h} drawn {d}')
    # the move arrows stand at the middle of the chosen: the order keeps the next click off them
    sel = choose(ed, [902, 903, 900, 901])
    print('selection', sel, flush=True)
    press_drop(ed)
    last, took = drop_done(ed)
    print('drop', json.dumps(last)[:1200], flush=True)
    ed.settle(4)
    ed.shot('1_dropped')
    check(sorted(last.get('straight') or []) == [903], f'the model without a shape goes straight down: {last.get("straight")}')
    each = resting(last, 'first drop')
    check(sorted(each) == [900, 901, 902], f'three things fell by physics: {sorted(each)}')
    check(last.get('settled') is True, f'they came to rest: {last.get("settled")} after {last.get("sim_s")} s')
    if 902 in each:
        check(abs(each[902]['low'] - PLANK_Z) < 1.0, f'the drum lies on the thin plank, not under it: lowest point z {each[902]["low"]:.2f}')
    if 901 in each:
        check(abs(each[901]['low'] - 32) < 1.0 or abs(each[901]['low']) < 1.0, f'the crate lies on the step or the floor: z {each[901]["low"]:.2f}')
    first = place_of(ed, FALL)
    ns = nums(first[903])
    check(abs(ns[2]) < 1.0, f'the shapeless model stands on the floor: z {ns[2]}')
    check(first[900] != start[900] and first[901] != start[901], 'the things moved')
    toast = ed.call(cmd='ui').get('toast') or ''
    check('Упало' in toast, f'a plain message says what happened: {toast}')

    # one Ctrl+Z puts it all back; the same drop again lands the same
    ed.ctrl('z', frames=10)
    check(same(place_of(ed, FALL), {i: start[i] for i in FALL}), 'one Ctrl+Z puts every thing back')
    press_drop(ed)
    last2, _ = drop_done(ed)
    check(same(place_of(ed, FALL), first), f'the same drop again gives the same numbers: {place_of(ed, FALL)} vs {first}')
    ed.ctrl('z', frames=10)

    # Esc in the middle of the fall
    press_drop(ed)
    time.sleep(0.25)
    ed.key('Escape', frames=4)
    st, _ = drop_done(ed, 10)
    ed.settle(4)
    check(st.get('cancelled') is True, f'Esc stops the fall: {st}')
    check(same(place_of(ed, FALL), {i: start[i] for i in FALL}, 0.0), 'after Esc everything is where it was')
    ed.shot('2_after_esc')

    # outside the walls: back where it was, said plainly
    choose(ed, [904])
    press_drop(ed)
    last3, took3 = drop_done(ed)
    toast = ed.call(cmd='ui').get('toast') or ''
    check(last3.get('outside') == [904], f'the drum that fell out of the map is put back: {last3.get("outside")}')
    check(toast.startswith('Вылетело за край карты') and 'Упало' not in toast, f'and the message says so plainly: {toast}')
    check(place_of(ed, [904]) == {904: start[904]}, 'it stands where it stood')

    # over the lake: through the water to its bed
    choose(ed, [906])
    press_drop(ed)
    last5, _ = drop_done(ed)
    b5 = {b['id']: b for b in last5.get('bodies', [])}.get(906, {})
    check(abs(b5.get('low', 99)) < 1.0, f'the drum dropped over the lake lies on its bed, not on the water: lowest point z {b5.get("low")}')
    ed.ctrl('z', frames=10)

    # over a standing model without a collision shape: on its box
    choose(ed, [908])
    press_drop(ed)
    last6, _ = drop_done(ed)
    b6 = {b['id']: b for b in last6.get('bodies', [])}.get(908, {})
    top = ed.call(cmd='drop', op='shape', ent=907).get('drawn', {}).get('hi', [0, 0, 0])[1]
    check(abs(b6.get('low', 99) - top) < 1.0, f'the drum over the shapeless model lies on its box: lowest point z {b6.get("low")}, box top {top:.1f}')
    check((last6.get('still') or {}).get('model_boxes', 0) >= 1, f'the model stood in by its box: {last6.get("still")}')
    ed.ctrl('z', frames=10)
    # a pile of 30
    choose(ed, [900])
    ed.call(cmd='ui', panel='props')
    ed.settle(6)
    into_view(ed, 'card:scatter:n')
    ed.click('card:scatter:n', frames=3)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, frames=2)
    ed.inp({'text': '30'}, frames=2)
    ed.key('Enter', frames=4)
    n_before = len(ed.call(cmd='list', **{'class': 'prop_physics'}, limit=500)['entities'])
    hist0 = ed.call(cmd='history')

    # while it falls nothing else changes the map: Ctrl+Z, Delete, a click are refused; Esc takes the copies out
    ed.click('card:scatter', frames=2)
    time.sleep(0.3)
    ed.ctrl('z', frames=4)
    t_z = said(ed)
    ed.key('Delete', frames=4)
    t_del = said(ed)
    ed.inp({'move': center_px(ed, 901)}, {'wait': 2}, {'click': 'left'}, frames=4)
    t_click = said(ed)
    busy = ed.call(cmd='drop', op='status')
    ed.shot('4_wait')
    check(busy.get('active') is True, f'the pile still falls: {busy.get("steps")} steps')
    for what, t in (('Ctrl+Z', t_z), ('Delete', t_del), ('a click', t_click)):
        check('Подождите, пока вещи улягутся' in t, f'{what} during the fall is refused plainly: {t}')
    ed.key('Escape', frames=4)
    st, _ = drop_done(ed, 10)
    ed.settle(4)
    check(st.get('cancelled') is True, f'Esc stops the pile: {st}')
    check(len(ed.call(cmd='list', **{'class': 'prop_physics'}, limit=500)['entities']) == n_before, 'after Esc not one copy is left')
    check(ed.call(cmd='history') == hist0, 'and the history is as before the pile')

    choose(ed, [900])
    ed.call(cmd='ui', panel='props')
    ed.settle(6)
    into_view(ed, 'card:scatter')
    t0 = time.time()
    ed.click('card:scatter', frames=2)
    last4, took4 = drop_done(ed, 120)
    print('pile', json.dumps({k: last4.get(k) for k in ('steps', 'sim_s', 'wall_s', 'settled', 'deepest', 'outside', 'fastest', 'still')}), flush=True)
    made = last4.get('made') or []
    check(len(made) == 30, f'30 drums thrown: {len(made)}')
    check(last4.get('wall_s', 99) < 30, f'the pile settles within 30 s of wall time: {last4.get("wall_s"):.1f} s ({last4.get("sim_s")} s of fall)')
    check(last4.get('settled') is True, 'every drum of the pile came to rest')
    resting(last4, 'the pile')
    ed.call(cmd='camera', pos=[200, 16, 220], ang=[38, 80])
    ed.settle(10)
    ed.shot('3_pile')
    n_after = len(ed.call(cmd='list', **{'class': 'prop_physics'}, limit=500)['entities'])
    check(n_after == n_before + 30, f'the copies are on the map: {n_after - n_before}')
    ed.ctrl('z', frames=10)
    check(len(ed.call(cmd='list', **{'class': 'prop_physics'}, limit=500)['entities']) == n_before, 'one Ctrl+Z takes the whole pile away')
    ed.ctrl('y', frames=10)
    pile = place_of(ed, made)

    # save, reopen
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    ed.stop()
    ed = Ed(tag + 'b', args=[vmf], scale=scale)
    ed.wait_loaded()
    check(same(place_of(ed, made), pile), 'after reopening the pile lies as it fell')

    # another map opened in the middle of a fall: its things of the same numbers stay as its file has them
    ed.call(cmd='camera', pos=[300, 256, 1300], ang=[89.9, 90])
    ed.settle(10)
    choose(ed, [902])
    press_drop(ed)
    time.sleep(0.2)
    mid = ed.call(cmd='drop', op='status')
    check(mid.get('active') is True, f'the drum is still falling when the other map is opened: {mid.get("steps")} steps')
    ed.call(cmd='open', path=vmf2, force=True)
    ed.wait_loaded()
    ed.settle(30)
    st = ed.call(cmd='drop', op='status')
    fresh = place_of(ed, [902])
    check(st.get('active') is False, f'the fall ended with the old map: {st}')
    check(same(fresh, {902: start[902]}, 0.0), f'on the new map 902 is where its file puts them: {fresh}')

    # a drag in progress when a fall starts goes back; the button let go after the fall moves nothing
    ed.call(cmd='camera', pos=[300, 256, 1300], ang=[89.9, 90])
    ed.settle(10)
    choose(ed, [900])
    h0 = len(ed.call(cmd='history')['undo'])
    at = center_px(ed, 900)
    ed.inp({'move': at}, {'wait': 2}, {'press': 'left'}, {'wait': 2}, {'drag': {'to': [at[0] + 90, at[1]], 'frames': 8}}, {'wait': 2}, frames=3)
    carried = (ed.call(cmd='ui').get('handles') or {}).get('drag')
    r = ed.call(cmd='drop', op='start')
    ed.inp({'drag': {'to': [at[0] + 180, at[1] + 40], 'frames': 8}}, {'wait': 2}, frames=3)
    after = (ed.call(cmd='ui').get('handles') or {}).get('drag')
    check(carried is not None and after is None, f'the drum was being carried, and the fall let go of it: {carried} -> {after}')
    lastd, _ = drop_done(ed)
    landed = place_of(ed, [900])
    ed.inp({'drag': {'to': [at[0] + 220, at[1] + 60], 'frames': 4}}, {'release': 'left'}, {'wait': 4}, frames=6)
    print('drag then fall', carried, json.dumps(r)[:300], flush=True)
    check(r.get('started') is True, f'the fall starts while the button is held: {r}')
    hist = ed.call(cmd='history')['undo']
    check(len(hist) == h0 + 1 and hist[-1]['label'] == 'Уронить', f'one step, the fall, and no move from the drag: {[g["label"] for g in hist[h0:]]}')
    check(place_of(ed, [900]) == landed, f'letting the button go after the fall moves nothing: {place_of(ed, [900])} vs {landed}')
    ed.ctrl('z', frames=10)
    check(same(place_of(ed, [900]), {900: start[900]}, 0.0), f'one Ctrl+Z puts the drum where the file has it: {place_of(ed, [900])}')
    ed.ctrl('y', frames=10)
    ed.ctrl('z', frames=10)

    # the window's close button in the middle of a pile: the copies go, the map is as before, the program
    # closes without asking about changes it never had
    check(ed.unsaved() is False, 'the map has nothing unsaved before the pile')
    before = open(vmf2, 'rb').read()
    pid = ed.proc.pid
    r = ed.call(cmd='drop', op='scatter', ids=[904], count=20, radius=60.0, seed=3)
    check(r.get('started') is True and ed.unsaved() is True, f'the pile is falling, its copies make the map unsaved: {str(r)[:200]}')
    ed.call(cmd='input', steps=['close_window'])
    try:
        code = ed.proc.wait(20)
    except subprocess.TimeoutExpired:
        code = None
        ed.shot('5_close_asks')
    check(code == 0, f'the editor closed by its window button during the fall, without a question: exit {code} (pid {pid})')
    check(open(vmf2, 'rb').read() == before, 'the map file is untouched')
finally:
    ed.stop()
finish()
if not FAILS:
    for n in ('rhdrop', 'rhdrop2'):
        shutil.rmtree(f'{MAPS}/{n}', ignore_errors=True)
