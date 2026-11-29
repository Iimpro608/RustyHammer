"""Build branch through input: limits window, «Собрать» dialog (defaults off), draft and area builds into the sandbox out dir, cancel."""
import os, re, struct, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *

e = Ed('b2')


def bs():
    return e.call(cmd='compile', op='status')


def lumps(bsp):
    """Sizes of the BSP lumps the area check reads: brushes, faces, displacements and the entity text."""
    with open(bsp, 'rb') as f:
        head = f.read(8 + 64 * 16)
        def lump(k):
            ofs, ln = struct.unpack_from('<ii', head, 8 + k * 16)
            return ofs, ln
        ofs, ln = lump(0)
        f.seek(ofs)
        ents = f.read(ln).decode('latin-1')
    return dict(brushes=lump(18)[1] // 12, faces=lump(7)[1] // 56, disps=lump(26)[1] // 176), ents


def area_at(place, want_disp):
    """An area build at one of the map's places, picked through the «Места» menu: what was cut, sealed and compiled."""
    for _ in range(4):
        if e.rect(f'place:{place}'):
            break
        if not e.ui().get('popup_open'):
            e.click('menu:Места', frames=6)
        e.settle(6)
    if not e.rect(f'place:{place}'):
        check(False, f'{place}: not in the «Места» menu')
        e.key('Escape', frames=4)
        return
    e.click(f'place:{place}', frames=10)
    e.settle(10)
    check(start('area'), f'{place}: area build started from the dialog: {bs().get("plan")}')
    j, dt = wait_job()
    a = (j or {}).get('area') or {}
    check(j and j['mode'] == 'area' and j.get('exit') == 0, f'{place}: area finished exit={j and j.get("exit")} in {dt:.0f} s, error={j and j.get("error")}')
    check(a.get('solids', 0) > 0, f'{place}: brushes kept in the cut: {a}')
    path = W + '/out/area/rp_wf_edit.vmf'
    if not os.path.exists(path):
        check(False, f'{place}: no cut VMF in out/area')
        return
    vmf = open(path, encoding='utf-8', errors='replace').read()
    walls = re.findall(r'"id" "99000000\d"', vmf)
    check(len(walls) == 6, f'{place}: six sky walls seal the cut: {len(walls)}')
    check('"light_environment"' in vmf and re.search(r'"skyname" "[^"]+"', vmf) is not None, f'{place}: the map\'s sun and sky kept')
    starts = re.findall(r'"classname" "info_player_start"[^}]*?"origin" "([^"]+)"', vmf)
    pts = []
    for m in re.finditer(r'"id" "99000000\d"', vmf):
        wall = vmf[m.start():vmf.find('\n\t}\n', m.start())]
        pts += [[float(v) for v in g.groups()] for g in re.finditer(r'\((-?[\d.e+]+) (-?[\d.e+]+) (-?[\d.e+]+)\)', wall)]
    lo = [min(q[k] for q in pts) for k in range(3)] if pts else None
    hi = [max(q[k] for q in pts) for k in range(3)] if pts else None
    sp = [float(v) for v in starts[0].split()] if len(starts) == 1 else None
    check(sp is not None and lo is not None and all(lo[k] < sp[k] < hi[k] for k in range(3)), f'{place}: one spawn inside the walls: {starts} in {lo}..{hi}')
    if want_disp:
        check('dispinfo' in vmf, f'{place}: the ground patches are in the cut')
    bsp = W + '/out/area/rp_wf_edit.bsp'
    if os.path.exists(bsp):
        n, ents = lumps(bsp)
        print(f'{place}: lumps {n}')
        check(n['brushes'] > 6 and n['faces'] > 0, f'{place}: compiled brushes and faces: {n}')
        if want_disp:
            check(n['disps'] > 0, f'{place}: displacements compiled: {n["disps"]}')
        check('light_environment' in ents and 'info_player_start' in ents, f'{place}: sun and spawn in the compiled entities')
    else:
        check(False, f'{place}: no BSP in out/area')
    log = W + '/out/area/vbsp.log'
    text = open(log, encoding='utf-8', errors='replace').read() if os.path.exists(log) else ''
    check(text and 'leaked' not in text.lower(), f'{place}: vbsp ran without a leak')
    e.settle(6)
    print(e.shot(f'area_{place}'))


def start(mode):
    """F9, the mode, «Собрать»: True once a job of that mode runs. «Собрать» waits for the dialog's plan, and the
    previous job stays readable until the new one starts."""
    e.key('F9', frames=8)
    for _ in range(60):
        if (bs().get('plan') or {}).get(mode):
            break
        time.sleep(1)
    e.click(f'build:mode:{mode}')
    e.settle(4)

    def running():
        j = bs().get('job') or {}
        return j.get('mode') == mode and j.get('running')

    for _ in range(2):
        e.click('build:go', frames=8)
        t0 = time.time()
        while time.time() - t0 < 15 and not running():
            time.sleep(0.5)
        if running():
            return True
    return False


def wait_job(limit=900):
    t0 = time.time()
    while time.time() - t0 < limit:
        j = bs().get('job') or {}
        if j and not j.get('running'):
            return j, time.time() - t0
        time.sleep(1)
    return bs().get('job'), time.time() - t0


try:
    e.wait_loaded()
    e.settle(20)
    game_maps = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod/maps/rp_wf_edit.bsp'
    before = os.path.getmtime(game_maps) if os.path.exists(game_maps) else None

    # limits window from the status bar
    for _ in range(30):
        if e.rect('status:limits'):
            break
        e.settle(10)
    r = e.rect('status:limits')
    check(r is not None, f'limits chip in the status bar: {r}')
    if r:
        e.click('status:limits', frames=8)
        lim = e.call(cmd='limits')
        print('limits:', str(lim)[:400])
        check(lim.get('open') is True or lim.get('window') is True or 'rows' in lim, 'limits window opened by the chip')
        print(e.shot('limits'))
        e.call(cmd='limits', open=False)
        e.settle(4)

    # build dialog from the strip button
    e.click('tool:Собрать', frames=8)
    s = bs()
    check(s['dialog'] and s['install'] is False and s['launch'] is False and s['gentle'] is False, f"dialog open, nothing ticked by default: install={s['install']} launch={s['launch']} gentle={s['gentle']}")
    for _ in range(60):
        if (bs().get('plan') or {}).get('draft'):
            break
        time.sleep(1)
    e.settle(6)
    u = e.ui()['rects']
    modes = sorted(k for k in u if k.startswith('build:mode:'))
    check(modes == ['build:mode:area', 'build:mode:draft', 'build:mode:full'], f'modes shown: {modes}')
    print(e.shot('dialog'))
    e.click('build:mode:draft')
    e.click('build:go', frames=8)
    j = bs().get('job')
    check(j and j['mode'] == 'draft', f'draft started from the dialog: {j and j["mode"]}')
    e.settle(30)
    print(e.shot('draft_running'))
    j, dt = wait_job()
    check(j and j.get('exit') == 0, f'draft finished exit={j and j.get("exit")} in {dt:.0f} s, error={j and j.get("error")}')
    print('draft done:', j.get('done'), j.get('finished'))
    e.settle(6)
    print(e.shot('draft_done'))
    check(os.path.exists(W + '/out/rp_wf_edit.bsp'), 'BSP in the sandbox out dir')

    # area around the camera, opened with F9, at three kinds of place: displacement field, a street, underground
    e.key('F9', frames=8)
    check(bs()['dialog'], 'F9 opens the dialog')
    e.key('Escape', frames=6)
    check(not bs()['dialog'], 'Esc closes the dialog')
    for place, disp in (('field_o0', True), ('hamlet_street', False), ('crypt_hall_mid', False)):
        area_at(place, disp)

    # full, cancelled through the job window button
    check(start('full'), f'full build started from the dialog: {bs().get("plan")}')
    time.sleep(6)
    e.settle(4)
    for _ in range(20):
        if e.rect('build:cancel'):
            break
        e.settle(10)
    e.click('build:cancel', frames=8)
    j, dt = wait_job(120)
    check(j and j.get('cancelled') and not j.get('running'), f'full build cancelled: cancelled={j and j.get("cancelled")} exit={j and j.get("exit")} after {dt:.0f} s')
    e.settle(6)
    print(e.shot('cancelled'))
    after = os.path.getmtime(game_maps) if os.path.exists(game_maps) else None
    check(before == after, f'game maps folder untouched: {before} == {after}')
finally:
    e.stop()
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
