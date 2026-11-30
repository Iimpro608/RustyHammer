"""Unsaved work after the editor dies, on small maps (a new map is one). Things are added by real input, the editor
ends in some way, and the next start must answer for the work.

  panic    the panic hook writes the copy (crash_test);
  timed    nothing special happens: a copy must appear by itself, then the process is killed;
  hang     the main thread stops (crash_test hang) and the process is killed a few seconds later: only a copy written
           off the main thread can survive;
  gpu      the graphics device is lost (as when the driver resets the card): bevy quits without the panic hook;
  kill5    «Дом целиком» is placed on a new map and the process is killed 5 s later; after the restart the offer is
           taken by a click and the house is whole again;
  two      two editors on one map: B, without changes, closes cleanly; A's copy must survive it;
  changed  another program changes the map after the copy was made: the copy is not laid over the map, the two
           choices are shown, «Открыть как отдельную карту» gives a second file and leaves the map byte for byte;
  saved    after Ctrl+S and a clean exit, and after Ctrl+S and a kill, nothing is offered;
  world    a change of the sky alone (a world setting, no thing touched) comes back too;
  kill5wf  kill5 on a big map (not run unless named): a copy of the Widows Field working copy, given with --big.
           The copy must be on disk within 3 s of the click with no frame over 50 ms meanwhile.

The sandbox is deleted when every case passed; shots and logs stay.

usage: python crash_copy.py <exe> [--scale 1.5] [--big <map.vmf>] [case ...]"""
import glob, hashlib, json, os, shutil, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

A.W = A.SB + '/sbcrash'
A.SHOTS, A.MAPS, A.FILES = A.W + '/shots', A.W + '/maps', A.W + '/files'
A.EXE = A.W + '/bin/wfcrash.exe'
ALL = ['panic', 'timed', 'hang', 'gpu', 'kill5', 'two', 'changed', 'saved', 'world']
argv = sys.argv[1:]
SCALE = 1.0
BIG = A.SB + '/qa/edit0/rp_widowsfield_a1.vmf'
if '--big' in argv:
    i = argv.index('--big')
    BIG = argv[i + 1]
    del argv[i:i + 2]
if '--scale' in argv:
    i = argv.index('--scale')
    SCALE = float(argv[i + 1])
    del argv[i:i + 2]
if not argv:
    raise SystemExit(__doc__)
SRC = argv[0]
CASES = argv[1:] or ALL
for c in CASES:
    if c not in ALL + ['kill5wf']:
        raise SystemExit(f'unknown case {c}')
AUTO = A.W + '/autosave'
ADDED = 3
SC = f's{int(SCALE * 10)}'


def copies():
    """Copies of unsaved work on disk: the changes and the whole map per editor now, one file per map in older builds."""
    return sorted(glob.glob(AUTO + '/*.crash.delta') + glob.glob(AUTO + '/*.crash.vmf') + glob.glob(AUTO + '/*.autosave.vmf'))


def both_files():
    """The whole map follows the changes a moment later."""
    t0 = time.time()
    while time.time() - t0 < 15 and not glob.glob(AUTO + '/*.crash.vmf'):
        time.sleep(0.25)
    time.sleep(0.5)
    return copies()


def fresh():
    for d in ('maps', 'out', 'lad', 'autosave', 'edit'):
        shutil.rmtree(f'{A.W}/{d}', ignore_errors=True)
    for f in ('settings.json', 'prefs.json'):
        if os.path.exists(f'{A.W}/{f}'):
            os.remove(f'{A.W}/{f}')
    os.makedirs(AUTO)
    os.makedirs(A.MAPS)
    A.install_copy(SRC)
    m = A.make_map('crashmap', extra=A.ents)
    json.dump({'autosave_min': 1, 'tour_done': True}, open(A.W + '/settings.json', 'w', encoding='utf-8'))
    return m


def count(e):
    return len(e.call(cmd='list', model=A.WALLM)['entities'])


def add_things(e):
    e.call(cmd='select', ids=[300])
    e.settle(4)
    v = e.view()
    e.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, frames=3)
    for _ in range(ADDED):
        e.ctrl('d', frames=8)
    n = count(e)
    check(n == 2 + ADDED, f'{ADDED} copies added by Ctrl+D: {n} wall pieces')
    return time.time()


def start(tag, *args):
    e = A.Ed(f'{tag}_{SC}', args=list(args), scale=SCALE)
    e.wait_loaded()
    e.settle(10)
    return e


def said(path):
    """How many changes a copy says it holds; None for a copy of a build that did not say."""
    if path.endswith('.delta'):
        try:
            d = json.load(open(path, encoding='utf-8'))
        except (OSError, ValueError):
            return 0
        return len(d['changes']) + len(d['solids']) + len(d['world'])
    try:
        tail = open(path, 'rb').read()[-4096:].decode('utf-8', 'replace')
    except OSError:
        return 0
    if 'rusty_hammer_copy' not in tail:
        return None
    for l in tail[tail.rindex('rusty_hammer_copy'):].splitlines():
        p = l.split('"')
        if len(p) >= 5 and p[1] == 'changes':
            return int(p[3])
    return 0


def wait_copy(t0, limit, want=ADDED):
    """Until a copy with all `want` changes is on disk; seconds since t0."""
    while time.time() - t0 < limit:
        if any(said(c) is None or said(c) >= want for c in copies()):
            break
        time.sleep(0.25)
    return time.time() - t0


def log_lines():
    keys = ('копи', 'СБОЙ', 'зависани')
    print('  log:', *[l[-170:] for l in A.log_text().splitlines() if any(k in l for k in keys)][-12:], sep='\n    ')


def offer(e):
    return e.call(cmd='status').get('restore_offer')


def take_back(e, want, what):
    """The offer is answered by a click on its first button; `want` things must be there afterwards."""
    o = offer(e)
    check(bool(o), f'the next start offers the work back: {o}')
    if not o:
        return False
    print('  ' + e.shot('offer'))
    r = e.rect('restore:yes')
    check(bool(r), f'«Восстановить несохранённое» is on screen: {[k for k in e.rects() if k.startswith("restore")]}')
    if not r:
        return False
    e.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=10)
    n = what(e)
    check(n == want, f'taken back by a click: {n} of {want}')
    check(not offer(e), 'the offer is gone once answered')
    print('  ' + e.shot('restored'))
    return n == want


def die(case):
    """One way for the editor to end with three unsaved things; then the restart."""
    m = fresh()
    e = start(f'{case}_a', m)
    try:
        t0 = add_things(e)
        if case == 'panic':
            time.sleep(1.0)
            e.settle(4)
            e.try_call(cmd='crash_test', confirm='crash')
            e.proc.wait(60)
            check(e.proc.returncode == 101, f'the panic ended the editor with 101: {e.proc.returncode}')
        elif case == 'timed':
            s = wait_copy(t0, 150)
            check(bool(copies()), f'a copy appeared by itself {s:.1f} s after the last edit')
        elif case == 'gpu':
            time.sleep(1.0)
            e.settle(4)
            ok, r = e.try_call(cmd='crash_test', confirm='gpu')
            check(ok, f'the device is taken away: {r}')
            if ok:
                e.proc.wait(60)
                check(e.proc.returncode is not None, f'the editor ended after losing the device: {e.proc.returncode}')
        else:
            time.sleep(1.0)
            e.settle(4)
            ok, r = e.try_call(cmd='crash_test', confirm='hang')
            check(ok, f'the hang test is accepted: {r}')
            # the owner gives up on a frozen window after a while
            time.sleep(20)
    finally:
        e.stop()
    log_lines()
    check(bool(copies()), f'a copy is on disk after the editor died: {[os.path.basename(c) for c in copies()]}')
    e = start(f'{case}_b', m)
    try:
        o = offer(e)
        if o:
            check(o.get('changes', 0) >= ADDED, f'with every added thing: {o.get("changes")} changes')
        take_back(e, 2 + ADDED, count)
    finally:
        e.stop()


def house_parts(e):
    return len(e.call(cmd='house', op='info')['parts'])


CAM = dict(pos=[0, -700, 420], ang=[30, 90])


def look(e, name):
    """The 3D view from the fixed spot with the cursor out of the way; the middle of it, as numbers."""
    from PIL import Image
    e.call(cmd='camera', **CAM)
    v = e.view()
    e.inp({'move': [v[0] + 30, v[3] - 30]}, {'wait': 4}, frames=10)
    time.sleep(1.0)
    e.settle(6)
    p = e.shot(name)
    print('  ' + p)
    im = Image.open(p).convert('L')
    w, h = im.size
    return list(im.crop((int(w * 0.15), int(h * 0.15), int(w * 0.55), int(h * 0.75))).resize((160, 120)).tobytes())


def differ(a, b):
    return sum(abs(x - y) for x, y in zip(a, b)) / len(a)


def kill5():
    fresh()
    e = A.Ed(f'kill5_a_{SC}', args=['--start'], scale=SCALE)
    try:
        t0 = time.time()
        while time.time() - t0 < 120 and not e.try_call(cmd='app', op='state')[0]:
            time.sleep(0.5)
        e.call(cmd='new_map', name='dom', size='small', ground='grass', time='day', dir=A.MAPS, force=True)
        e.wait_loaded()
        time.sleep(2)
        e.settle(10)
        m = e.call(cmd='app', op='state')['map']
        st = e.call(cmd='status')
        check(os.path.exists(m) and not st.get('unsaved'), f'the new map is a saved file: {m}, unsaved {st.get("unsaved")}')
        # the first new map of a profile opens «Как пользоваться»
        e.key('Escape', frames=6)
        ground = look(e, 'ground')
        if e.rect('seg:Дом целиком') is None:
            if e.rect('tool:Стена') is None:
                e.click('group:build')
            e.click('tool:Стена')
        e.click('seg:Дом целиком')
        e.click('build:house_size:s')
        v = e.view()
        n0 = house_parts(e)
        e.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2 + 40]}, {'wait': 6}, frames=6)
        e.inp({'click': 'left'}, frames=12)
        placed = time.time()
        n = house_parts(e)
        check(n > n0, f'«Дом целиком» placed by a click: {n - n0} pieces')
        e.key('Escape', frames=4)
        house = look(e, 'house')
        check(differ(house, ground) > 6, f'the house is in the picture: differs from bare ground by {differ(house, ground):.1f}')
        check(house_parts(e) == n, 'nothing more was touched after the click')
        time.sleep(max(0.0, placed + 5.0 - time.time()))
        e.proc.kill()
        e.proc.wait(60)
        print(f'  killed {time.time() - placed:.1f} s after the click')
    finally:
        e.stop()
    log_lines()
    check(bool(copies()), f'a copy is on disk after the kill: {[os.path.basename(c) for c in copies()]}')
    e = start('kill5_b', m)
    try:
        check(house_parts(e) == n0, f'the map file itself has no house: {house_parts(e)} pieces')
        if take_back(e, n, house_parts):
            back = look(e, 'house_back')
            d_house, d_ground = differ(back, house), differ(back, ground)
            check(d_house < 0.3 * d_ground, f'the house is drawn again as it was: differs from the house by {d_house:.1f}, from bare ground by {d_ground:.1f}')
    finally:
        e.stop()


def kill5wf():
    """The house on a big map: the copy follows the click within seconds and no frame waits for it."""
    fresh()
    d = A.MAPS + '/big'
    os.makedirs(d)
    m = d + '/' + os.path.basename(BIG)
    shutil.copy2(BIG, m)
    try:
        e = A.Ed(f'kill5wf_a_{SC}', args=[m], scale=SCALE, extra_env={'WF_CONTINUOUS': '1'})
        try:
            e.wait_loaded()
            t0 = time.time()
            while time.time() - t0 < 300:
                c = e.call(cmd='status').get('catalog') or {}
                if c.get('ready') and not c.get('thumbs_pending'):
                    break
                time.sleep(0.5)
            # the catalogue goes on tagging models for a while after the map is usable
            time.sleep(45)
            e.settle(10)
            e.key('Escape', frames=6)
            st = e.call(cmd='status')
            print(f'  {os.path.getsize(m) / 1e6:.0f} MB, {st.get("counts")}')
            check(not st.get('unsaved'), 'the big map opens with nothing unsaved')
            one = e.call(cmd='list', expr='class=prop_static', limit=1)['entities'][0]
            o = one['origin']
            # the first copy of a session is written at once and reads the map's file for its hash: an edit
            # before the house, so that the house is timed as any later edit is
            e.call(cmd='move', ids=[one['id']], delta=[0, 0, 8])
            wait_copy(time.time(), 30, 1)
            both_files()
            CAM.update(pos=[o[0] - 500, o[1] - 500, o[2] + 450], ang=[30, 45])
            ground = look(e, 'ground')
            if e.rect('seg:Дом целиком') is None:
                if e.rect('tool:Стена') is None:
                    e.click('group:build')
                e.click('tool:Стена')
            e.click('seg:Дом целиком')
            e.click('build:house_size:s')
            v = e.view()
            n0 = house_parts(e)
            e.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2 + 40]}, {'wait': 6}, frames=6)
            e.call(cmd='perf', reset=True)
            time.sleep(4)
            quiet = e.call(cmd='perf', reset=True)
            e.inp({'click': 'left'}, frames=12)
            placed = time.time()
            n = house_parts(e)
            check(n > n0, f'«Дом целиком» placed by a click: {n - n0} pieces')
            # the click itself (new brushes, redraw) is not the copy's doing
            time.sleep(1.0)
            e.call(cmd='perf', reset=True)
            while time.time() - placed < 30 and not any(c.endswith('.delta') and said(c) >= n - n0 for c in copies()):
                time.sleep(0.05)
            took = time.time() - placed
            both_files()
            busy = e.call(cmd='perf', reset=True)
            check(took <= 3.0, f'the copy with the house is on disk {took:.1f} s after the click')
            check(busy['ms_max'] <= 50, f'no frame over 50 ms while the copy was written: longest {busy["ms_max"]:.1f} ms (quiet before: {quiet["ms_max"]:.1f} ms), {busy["hitches_50ms"]} over 50')
            e.key('Escape', frames=4)
            house = look(e, 'house')
            check(differ(house, ground) > 3, f'the house is in the picture: differs from the ground by {differ(house, ground):.1f}')
            time.sleep(max(0.0, placed + 5.0 - time.time()))
            e.proc.kill()
            e.proc.wait(60)
            print(f'  killed {time.time() - placed:.1f} s after the click')
        finally:
            e.stop()
        log_lines()
        print('  on disk:', *[f'{os.path.basename(c)} {os.path.getsize(c) / 1e3:.0f} KB' for c in copies()], sep='\n    ')
        e = start('kill5wf_b', m)
        try:
            check(house_parts(e) == n0, f'the map file itself has no house: {house_parts(e) - n0} pieces more')
            if take_back(e, n, house_parts):
                back = look(e, 'house_back')
                d_house, d_ground = differ(back, house), differ(back, ground)
                check(d_house < 0.3 * d_ground, f'the house is drawn again as it was: differs from the house by {d_house:.1f}, from the ground by {d_ground:.1f}')
        finally:
            e.stop()
    finally:
        # one copy of the big map at a time
        shutil.rmtree(d, ignore_errors=True)
        for c in copies():
            os.remove(c)


def two():
    m = fresh()
    a = start('two_a', m)
    b = None
    try:
        t0 = add_things(a)
        s = wait_copy(t0, 150)
        mine = both_files()
        check(bool(mine), f"A's copy is on disk after {s:.1f} s: {[os.path.basename(c) for c in mine]}")
        b = start('two_b', m)
        check(not offer(b), f"B is not offered the work of A, which is still running: {offer(b)}")
        check(count(b) == 2, f'B sees the map as saved: {count(b)} wall pieces')
        b.try_call(cmd='quit')
        try:
            b.proc.wait(60)
        except Exception:
            pass
        check(b.proc.returncode == 0, f'B closed cleanly: {b.proc.returncode}')
        left = copies()
        check(left == mine, f"A's copy survives B's clean exit: {[os.path.basename(c) for c in left]}")
    finally:
        a.stop()
        if b:
            b.stop()
    log_lines()
    c = start('two_c', m)
    try:
        take_back(c, 2 + ADDED, count)
    finally:
        c.stop()


def sha(p):
    return hashlib.sha256(open(p, 'rb').read()).hexdigest()


def changed():
    m = fresh()
    e = start('changed_a', m)
    try:
        t0 = add_things(e)
        s = wait_copy(t0, 150)
        check(bool(copies()), f'a copy is on disk after {s:.1f} s')
        check(any(c.endswith('.vmf') for c in both_files()), 'the whole map with the work is on disk too')
    finally:
        e.stop()
    # another program saves the map: one thing more, a newer time
    t = open(m, newline='').read()
    t += f'entity\r\n{{\r\n\t"id" "900"\r\n\t"classname" "prop_static"\r\n\t"model" "{A.WALLM}"\r\n\t"origin" "400 100 64"\r\n\t"angles" "0 90 0"\r\n}}\r\n'
    open(m, 'w', newline='').write(t)
    time.sleep(1.1)
    os.utime(m)
    before = sha(m)
    beside = set(glob.glob(os.path.dirname(m) + '/*.vmf'))
    e = start('changed_b', m)
    try:
        o = offer(e)
        check(bool(o) and o.get('same_map') is False, f'the copy is offered as one of another state of the map: {o}')
        print('  ' + e.shot('offer'))
        rects = [k for k in e.rects() if k.startswith('restore')]
        check(sorted(rects) == ['restore:delete', 'restore:open'], f'the two choices, and no «Восстановить»: {rects}')
        check(count(e) == 3, f'the map is as the other program left it: {count(e)} wall pieces')
        check(not e.call(cmd='status').get('unsaved'), 'nothing is laid over the map')
        if 'restore:open' in rects:
            e.click('restore:open', frames=10)
            e.wait_loaded()
            e.settle(10)
            now = e.call(cmd='app', op='state')['map']
            new = set(glob.glob(os.path.dirname(m) + '/*.vmf')) - beside
            check(len(new) == 1 and os.path.samefile(now, next(iter(new))), f'a second file beside the map is open: {now}, new {[os.path.basename(n) for n in new]}')
            check(count(e) == 2 + ADDED, f'it holds the unsaved work: {count(e)} wall pieces')
            check(sha(m) == before, 'the map itself is byte for byte as it was')
            check(not copies(), f'the copy is used up: {[os.path.basename(c) for c in copies()]}')
            check(not offer(e), 'nothing more is offered')
            print('  ' + e.shot('separate'))
    finally:
        e.stop()
    log_lines()


def save(e):
    e.ctrl('s', frames=20)
    t0 = time.time()
    while e.call(cmd='status').get('unsaved') and time.time() - t0 < 30:
        time.sleep(0.3)
    check(not e.call(cmd='status').get('unsaved'), 'Ctrl+S saved the map')


def saved():
    for how in ('exit', 'kill'):
        m = fresh()
        e = start(f'saved_{how}_a', m)
        try:
            t0 = add_things(e)
            wait_copy(t0, 8)
            time.sleep(0.5)
            save(e)
            if how == 'exit':
                time.sleep(1.0)
                e.try_call(cmd='quit')
                try:
                    e.proc.wait(60)
                except Exception:
                    pass
                check(e.proc.returncode == 0, f'closed cleanly: {e.proc.returncode}')
            else:
                e.proc.kill()
                e.proc.wait(60)
        finally:
            e.stop()
        check(not copies(), f'after save and {how} no copy is left: {[os.path.basename(c) for c in copies()]}')
        e = start(f'saved_{how}_b', m)
        try:
            check(not offer(e), f'after save and {how} nothing is offered: {offer(e)}')
            check(count(e) == 2 + ADDED, f'the saved things are in the map: {count(e)}')
        finally:
            e.stop()


def world():
    m = fresh()
    e = start('world_a', m)
    try:
        was = e.call(cmd='world', op='info')
        skies = e.call(cmd='world', op='skies')
        cur = next((l.split('"')[3] for l in open(m).read().splitlines() if '"skyname"' in l), '')
        sky = next(s for s in skies if s != cur)
        e.call(cmd='world', op='sky', sky=sky)
        e.settle(6)
        t0 = time.time()
        st = e.call(cmd='status')
        check(st.get('unsaved'), f'the sky {cur} → {sky} is an unsaved change')
        s = wait_copy(t0, 150, 1)
        check(bool(copies()), f'a copy with the world setting alone appeared after {s:.1f} s')
        _ = was
    finally:
        e.stop()
    log_lines()
    e = start('world_b', m)
    try:
        o = offer(e)
        check(bool(o), f'the next start offers it: {o}')
        if o:
            print('  ' + e.shot('offer'))
            e.click('restore:yes', frames=10)
            out = A.W + '/maps/world_back.vmf'
            e.call(cmd='save', path=out)
            got = next((l.split('"')[3] for l in open(out).read().splitlines() if '"skyname"' in l), '')
            check(got == sky, f'the sky is back: {got}')
    finally:
        e.stop()


for c in CASES:
    print(f'== {c} (scale {SCALE})', flush=True)
    {'kill5': kill5, 'kill5wf': kill5wf, 'two': two, 'changed': changed, 'saved': saved, 'world': world}.get(c, lambda: die(c))()
if not A.FAILS:
    for d in os.listdir(A.W):
        p = f'{A.W}/{d}'
        if os.path.isdir(p) and d != 'shots':
            shutil.rmtree(p, ignore_errors=True)
A.finish()
