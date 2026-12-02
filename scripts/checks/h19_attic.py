"""«Под крышей» on the roof card, by real input on the sbhouse test map. A room with a ceiling gets a gable roof
built with «открыто до крыши» chosen: the ceiling goes and the gables close the ends; one Ctrl+Z gives the
room and its ceiling back. Picked in «Править», the roof switches to «чердак» (a ceiling comes back, its top
drawn as the attic floor) and to «закрыто» (the ceiling stays, its top nodraw); each switch is one undo step.
Every state is saved; reopened, the choice and the ceiling are as saved. Draft compiles of the three: vbsp++
quiet, and «закрыто» draws fewer faces than «чердак». Frames from inside the room looking up.
usage: h19_attic.py"""
import os, shutil, subprocess, sys, time
from hlib import *
from bsp_lumps import lumps

tag = 'h19'
MAP = f'{W}/maps/{tag}.vmf'
shutil.copy2(TESTMAP, MAP)
install_copy()
ed = None
A, B = (-256, 64), (128, 384)
MID = ((A[0] + B[0]) / 2, (A[1] + B[1]) / 2)
NODRAW = 'TOOLS/TOOLSNODRAW'


def info():
    return ed.house(op='info')


def parts(kind):
    return [p for p in info()['parts'] if p['kind'] == kind]


def px(*pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def cam(pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(8)


def ctrl(k):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=10)
    ed.settle(6)


def save(copy=None):
    ctrl('s')
    t0 = time.time()
    while time.time() - t0 < 60 and ed.call(cmd='status')['unsaved']:
        time.sleep(0.3)
    ok = not ed.call(cmd='status')['unsaved']
    if copy:
        shutil.copy2(MAP, copy)
    return ok


def ceilings():
    return [c for c in parts('ceiling') if A[0] < c['poly'][0][0] < B[0] and A[1] < c['poly'][0][1] < B[1]]


def roof():
    rs = parts('roof')
    return rs[0] if rs else None


def look_up(name):
    ed.key('Escape')
    cam([MID[0], MID[1] - 60, 40], [-62, 90])
    ed.shot(name)


def tool():
    if ed.rect('seg:Править') is None:
        ed.click('group:build') if ed.rect('tool:Стена') is None else None
        ed.click('tool:Стена')


def choose(k):
    ed.click(f'build:attic:{k}')
    ed.settle(12)


try:
    ed = Ed(tag, {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.house(op='settings', plinth=False)
    ed.house(op='room', a=list(A), b=list(B))
    check(len(ceilings()) == 1, f'the room has its ceiling: {len(ceilings())}')
    floor_mat = next((s['mats'][0] for s in parts('floor') if s['group'] == ceilings()[0]['group']), None) if ceilings() else None

    # 1. built open to the roof
    ed.click('seg:Крыша')
    ed.click('build:roof:0')
    choose(2)
    check(info()['attic'] == 2, f'«открыто до крыши» chosen on the card: {info()["attic"]}')
    cam([MID[0], MID[1] - 900, 700], [35, 90])
    p = px((MID[0], MID[1], 0))[0]
    ed.inp({'move': p}, {'wait': 6}, frames=6)
    ed.inp({'click': 'left'}, frames=12)
    ed.settle(8)
    r = roof()
    check(r is not None and r['attic'] == 'open' and r['fill'], f'a roof open below, gables on: {r and (r["attic"], r["fill"])}')
    check(ceilings() == [], f'the ceiling went: {len(ceilings())}')
    ctrl('z')
    check(roof() is None and len(ceilings()) == 1, f'one Ctrl+Z: no roof, the ceiling back: {roof() is not None} {len(ceilings())}')
    ctrl('y')
    check(roof() is not None and ceilings() == [], 'Ctrl+Y: the open roof again')
    check(save(f'{W}/maps/{tag}_open.vmf'), 'saved open')
    look_up('1_open_up')

    # 2. «Править»: the same roof becomes an attic, then shut
    tool()
    ed.click('seg:Править')
    ed.house(op='select', ent=roof()['ent'])
    ed.settle(6)
    check(info()['attic'] == 2, f'the card shows it open: {info()["attic"]}')
    choose(0)
    cs = ceilings()
    check(roof()['attic'] == '' and len(cs) == 1, f'«чердак»: a ceiling under the roof: {roof()["attic"]!r} {len(cs)}')
    check(cs and cs[0]['mats'][0] != NODRAW and (floor_mat is None or cs[0]['mats'][0] == floor_mat), f'its top is the attic floor: {cs and cs[0]["mats"]} (room floor {floor_mat})')
    check(save(f'{W}/maps/{tag}_walk.vmf'), 'saved attic')
    look_up('2_attic_up')

    # a hatch into the attic, cut from below with «Проём»; open to the roof is then refused and the hatch stays
    tool()
    ed.click('seg:Проём')
    ed.click('build:op_w:64')
    cam([MID[0], MID[1] - 60, 40], [-62, 90])
    z = ceilings()[0]['z'][0]
    p = px((MID[0], MID[1], z))[0]
    ed.inp({'move': p}, {'wait': 6}, frames=6)
    ed.inp({'click': 'left'}, frames=12)
    ed.settle(8)
    cs = ceilings()
    check(len(cs) == 1 and len(cs[0]['holes']) == 1, f'a hatch in the attic floor: {cs and cs[0]["holes"]}')
    ed.shot('2b_hatch_up')
    ed.click('seg:Править')
    ed.house(op='select', ent=roof()['ent'])
    ed.settle(6)
    choose(2)
    cs = ceilings()
    check(roof()['attic'] == '' and len(cs) == 1 and len(cs[0]['holes']) == 1, f'open is refused while the hatch is there: {roof()["attic"]!r} {len(cs)}')
    check('люк' in (info().get('error') or ''), f'and says why: {info().get("error")}')
    ctrl('z')
    check(ceilings() and not ceilings()[0]['holes'], 'Ctrl+Z takes the hatch')
    ed.house(op='select', ent=roof()['ent'])
    ed.settle(6)
    tool()
    ed.click('seg:Править')
    ed.house(op='select', ent=roof()['ent'])
    choose(1)
    cs = ceilings()
    check(roof()['attic'] == 'shut' and len(cs) == 1 and cs[0]['mats'][0] == NODRAW, f'«закрыто»: the ceiling stays, its top nodraw: {roof()["attic"]!r} {cs and cs[0]["mats"]}')
    ctrl('z')
    cs = ceilings()
    check(roof()['attic'] == '' and len(cs) == 1 and cs[0]['mats'][0] != NODRAW, f'one Ctrl+Z: the attic again: {roof()["attic"]!r} {cs and cs[0]["mats"]}')
    ctrl('y')
    check(roof()['attic'] == 'shut', 'Ctrl+Y: shut again')
    check(save(f'{W}/maps/{tag}_shut.vmf'), 'saved shut')
    look_up('3_shut_up')
    ed.stop()

    # 3. reopened as saved
    ed = Ed(tag + 'b', {'WF_SCALE': '1.0'}, args=(MAP,))
    ed.wait_loaded()
    time.sleep(2)
    cs = ceilings()
    check(roof() and roof()['attic'] == 'shut' and len(cs) == 1 and cs[0]['mats'][0] == NODRAW, f'reopened: shut, its ceiling nodraw on top: {roof() and roof()["attic"]!r} {cs and cs[0]["mats"]}')
    ed.click('group:build') if ed.rect('tool:Стена') is None else None
    ed.click('tool:Стена')
    ed.click('seg:Править')
    ed.house(op='select', ent=roof()['ent'])
    ed.settle(6)
    check(info()['attic'] == 1, f'the card reads «закрыто»: {info()["attic"]}')
finally:
    if ed:
        ed.stop()


# h_vbsp.py compiles into its own fixed folder, not under WF_HOUSE_SB
VBSP_OUT = 'C:/Users/user/AppData/Local/Temp/claude/0a1e1aa33e4f77c7/ad01c0e5-85f9-4064-9bd8-a3cf152e68fa/scratchpad/sbhouse/vbsp'


def compile_(path):
    r = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'h_vbsp.py'), path], capture_output=True, text=True, errors='replace')
    bsp = f'{VBSP_OUT}/' + os.path.splitext(os.path.basename(path))[0] + '.bsp'
    return r, (lumps(bsp) if os.path.exists(bsp) else None)


got = {}
for st in ('walk', 'shut', 'open'):
    r, l = compile_(f'{W}/maps/{tag}_{st}.vmf')
    check(r.returncode == 0 and l is not None, f'vbsp++ on «{st}»: no leak, no warning')
    if r.returncode != 0:
        print(r.stdout[-1500:])
    got[st] = l or {}
    print(f'info: {st}: faces {got[st].get("faces")} leaves {got[st].get("leaves")} brushes {got[st].get("brushes")} primindices {got[st].get("primindices")}')
if all(got.values()):
    check(got['shut']['faces'] < got['walk']['faces'], f'«закрыто» draws fewer faces than «чердак»: {got["shut"]["faces"]} < {got["walk"]["faces"]}')
    check(got['shut']['primindices'] <= got['walk']['primindices'] and got['open']['primindices'] <= got['walk']['primindices'], f'no new t-junction patches: {[got[s]["primindices"] for s in ("walk", "shut", "open")]}')
print('FAILS', len(FAILS))
for f in FAILS:
    print(' -', f)
sys.exit(1 if FAILS else 0)
