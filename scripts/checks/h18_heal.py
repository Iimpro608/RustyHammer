"""Walls built by an older editor are offered to be rebuilt flush. Through real input on the sbhouse test map:
an older build (WF_OLD_EXE) puts up three stone walls with a door and a window and saves; one block of the
third is then moved in the file, the way an edit in another editor would. This build opens the map and
offers once «На карте 2 стены со швами от старой версии — выровнять все? 1 изменена вручную — не тронуты.»;
«Выровнять все» rebuilds the two in one undo step, flush by the rules h15_flush.py judges by (fill, no
t-junction, one outer plane, texture runs on, nothing vbsp would merge), the third is left as it was; the
offer also stands in «Проблемы» after «Не сейчас»; after saving and reopening nothing is offered.
usage: h18_heal.py [old exe]"""
import json, math, os, re, shutil, sys, time
from hlib import *
import flushlib as F

# the older build opens its tour over the viewport, and the door click would land on it
try:
    _s = json.load(open(W + '/settings.json', encoding='utf-8'))
except (OSError, ValueError):
    _s = {}
if not _s.get('tour_done'):
    _s['tour_done'] = True
    json.dump(_s, open(W + '/settings.json', 'w', encoding='utf-8'), indent=2)

OLD = sys.argv[1] if len(sys.argv) > 1 else os.environ.get('WF_OLD_EXE', SB + '/basetarget/release/rusty-hammer.exe')
tag = 'h18'
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
ed = None
YS = (-400, -800, -1200)


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def walls():
    return {round(w['a'][1]): w for w in ed.house(op='info')['parts'] if w['kind'] == 'wall'}


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def drag(a, b, frames=14):
    pa, pb = px(a, b)
    ed.inp({'move': pa}, {'wait': 2}, {'press': 'left'}, {'drag': {'to': pb, 'frames': frames}}, {'wait': 2}, {'release': 'left'}, frames=8)


def cut(kind, p, look):
    ed.click('seg:Проём')
    ed.click(f'build:op:{kind}')
    cam(*look)
    ed.inp({'move': px(p)[0]}, {'wait': 6}, frames=4)
    ed.inp({'click': 'left'}, frames=10)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=8)


def save():
    ctrl('s')
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='status')['unsaved']:
        time.sleep(0.3)
    return not ed.call(cmd='status')['unsaved']


def solids_of(text):
    return {s['id']: s for kv, sols in F.parse(text) for s in sols}


def flush(label, w, bs):
    """True when the wall's pieces meet the flush rules; prints the counts either way."""
    sol = [bs[s] for s in w['solids'] if s in bs]
    bad = [s['id'] for s in sol if not F.valid(s)]
    a, b, t = w['a'], w['b'], w['t']
    d = [b[0] - a[0], b[1] - a[1]]
    ln = math.hypot(*d)
    d = [d[0] / ln, d[1] / ln]
    tj = [x for x in F.t_junctions(sol) if -t / 2 - 1 <= (x[0][0] - a[0]) * d[0] + (x[0][1] - a[1]) * d[1] <= ln + t / 2 + 1]
    planes = F.coplanar(sol, w['mats'][0].upper(), [d[1], -d[0], 0])
    jumps = F.texture_jumps(sol)
    same = F.merging(sol)
    print(f'   {label}: {len(sol)} pieces, bad {len(bad)}, t-junctions {len(tj)}, outer planes {len(planes)}, texture jumps {len(jumps)}, merging {len(same)}', flush=True)
    return bool(sol) and not bad and not tj and len(planes) == 1 and not jumps and not same


def wait_offer(want, timeout=20):
    t0 = time.time()
    while time.time() - t0 < timeout:
        if (ed.rect('heal:yes') is not None) == want:
            return True
        ed.settle(4)
    return False


try:
    # 1. the older editor builds three walls with a door and a window each, and saves
    install_copy(OLD)
    ed = Ed(tag + 'old', {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    cam([-300, -1900, 900], [32, 90])
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Стена')
    ed.house(op='settings', plinth=False)
    for y in YS:
        cam([-300, y - 1400, 900], [32, 90])
        drag((0, y, 0), (384, y, 0))
        for kind, x, z in (('door', 80, 50), ('window', 260, 70)):
            cut(kind, (x, y - 20, z), ([200, y - 600, 200], [8, 90]))
        ed.click('seg:Стена')
    old = walls()
    check(sorted(old) == sorted(YS) and all(len(w['ops']) == 2 for w in old.values()), f'older build: three walls with a door and a window: {[(k, len(w["ops"])) for k, w in old.items()]}')
    check(save(), 'older build: saved')
    ed.stop()
    ed = None

    # 2. one block of the third wall moved 64 along x in the file, as another editor would
    text = open(MAP, encoding='utf-8', errors='replace').read()
    sid = old[-1200]['solids'][0]
    m = re.search(r'solid\s*\{\s*"id" "%d"' % sid, text)
    end = text.index('\n\t}\n', m.start()) if m else -1
    if m and end > 0:
        block = re.sub(r'\(([-\d.e]+) ([-\d.e]+) ([-\d.e]+)\)', lambda g: f'({float(g[1]) + 64:g} {g[2]} {g[3]})', text[m.start():end])
        text = text[:m.start()] + block + text[end:]
        open(MAP, 'w', encoding='utf-8', newline='').write(text)
    check(m is not None, f'a block of the third wall moved by hand in the file: {sid}')

    # 3. this build opens the map and offers to rebuild the two
    install_copy()
    ed = Ed(tag, {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    st = ed.house(op='stale')
    check(len(st['old']) == 2 and len(st['hand']) == 1, f'two walls of the older version, one changed by hand: {st}')
    check(wait_offer(True), 'the offer stands on the screen')
    t = ed.ui().get('texts') or []
    print('   offer:', st['offer'], flush=True)
    check(st['offer'] == 'На карте 2 стены со швами от старой версии — выровнять все? 1 изменена вручную — не тронуты.', f'the offer reads plainly: {st["offer"]}')
    ed.shot('1_offer')
    text0 = open(MAP, encoding='utf-8', errors='replace').read()
    bs0 = solids_of(text0)
    before = walls()
    print(f'info: as the older version left them: {[flush(f"wall y {y}", before[y], bs0) for y in YS[:2]]}', flush=True)

    # «Не сейчас»: gone from the screen, still in «Проблемы»
    ed.click('heal:later')
    check(wait_offer(False), '«Не сейчас» takes the offer off the screen')
    ed.inp({'key_down': 'Alt'}, {'key': 'p'}, {'key_up': 'Alt'}, frames=8)
    t0 = time.time()
    while ed.rect('problems:heal') is None and time.time() - t0 < 15:
        ed.settle(4)
    check(ed.rect('problems:heal') is not None, 'the same offer stands in «Проблемы»')
    ed.shot('2_problems')
    ed.click('problems:heal', frames=12)
    t0 = time.time()
    while time.time() - t0 < 20 and len(ed.house(op='stale')['old']) > 0:
        ed.settle(4)
    st = ed.house(op='stale')
    check(st['old'] == [] and len(st['hand']) == 1, f'after «Выровнять все»: none of the older version left, the one changed by hand untouched: {st}')
    now = walls()
    check(sorted(now[-1200]['solids']) == sorted(before[-1200]['solids']), 'the wall changed by hand keeps its blocks')
    check(sorted(now[-400]['solids']) != sorted(before[-400]['solids']), 'the older walls got new blocks')
    ctrl('z')
    check(len(ed.house(op='stale')['old']) == 2, 'one Ctrl+Z gives the older blocks back')
    ctrl('y')
    check(ed.house(op='stale')['old'] == [], 'Ctrl+Y rebuilds them again')
    check(save(), 'saved')
    bs = solids_of(open(MAP, encoding='utf-8', errors='replace').read())
    now = walls()
    for y in YS[:2]:
        check(flush(f'rebuilt wall at y {y}', now[y], bs), f'rebuilt wall at y {y}: every piece flush')
    ed.key('Escape')
    for name, pos, ang in (('3_graze', [-70, -450, 80], [4, 6]), ('3_front', [192, -1000, 120], [6, 90])):
        cam(pos, ang)
        ed.shot(name)
    ed.stop()

    # 4. reopened: nothing to offer
    ed = Ed(tag + 'b', {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    st = ed.house(op='stale')
    check(st['old'] == [] and not wait_offer(True, 6), f'reopened: nothing offered: {st}')
finally:
    if ed:
        ed.stop()

print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
