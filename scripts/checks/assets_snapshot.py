"""The build packs and walks the own files as they were at its start. Two own textures A and B in «Мои текстуры»,
only A on a wall; while the compilers run A's material on disk is changed to name B. The map must carry A as it was
and nothing of B (a walk that read the disk would bring B along). The game's own compilers, no tools++."""
import glob, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from assetslib import *  # noqa

tag = 'snap'
install_copy()
for d in ('/packs', '/out', '/autosave'):
    shutil.rmtree(W + d, ignore_errors=True)
vmf = make_map()
a_png = png(f'{FILES}/Старый кирпич.png', 300, 200, brick)
b_png = png(f'{FILES}/Синее.png', 128, 128, lambda x, y: (30, 60, 220))


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def made(ed, stem):
    p = next((p for p in ed.assets(op='packs')['packs'] if p['name'] == 'Мои текстуры'), None)
    hits = glob.glob(p['dir'] + f'/materials/**/{stem}.vmt', recursive=True) if p else []
    if not hits:
        return None
    v = hits[0].replace('\\', '/')
    return v.split('/materials/', 1)[1][:-4], v


def wait(pred, what, timeout=30):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.2)
    raise RuntimeError(f'timed out: {what}')


def create(ed, path, stem):
    ed.inp({'move': [700, 400]}, {'drag_file': path}, frames=3)
    ed.inp({'drop': path}, frames=8)
    ed.wait_rect('card:create')
    ed.click('card:use:wall')
    ed.click('card:create', frames=6)
    return wait(lambda: made(ed, stem), f'{stem} made')


ed = Ed(tag, args=[vmf], extra_env={'WF_TOOLSPP': 'none'})
try:
    ed.wait_loaded()
    check(ed.call(cmd='ui').get('simple') is SIMPLE, f'the editor is in «{LAYOUT}»')
    a, a_vmt = create(ed, a_png, 'staryy_kirpich')
    b, b_vmt = create(ed, b_png, 'sinee')
    check(a != b, f'two own textures: {a}, {b}')
    ed.call(cmd='camera', pos=[120, 256, 128], ang=[0, 0])
    ed.key('g', frames=6)
    c = mid(ed.view())
    ed.inp({'move': c}, frames=3)
    ed.inp({'click_at': c}, frames=4)
    ed.click('face:browse', frames=6)
    r = ed.wait_rect(f'mat:{a}')
    ed.settle(6)
    ed.click_at(*mid(r), frames=6)
    check((ed.call(cmd='face', op='info').get('material') or '').lower() == a, 'A on the wall')
    ed.key('Escape', frames=4)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    pack = ed.assets(op='state')['pack']
    check(set(pack) == {f'materials/{a}.vmt', f'materials/{a}.vtf'}, f'the build will pack A only: {pack}')
    before = open(a_vmt, 'rb').read()

    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.inp({'key': 'F9'}, frames=2) if not tiles else ed.click(tiles[0], frames=6)
    ed.wait_rect('build:go')
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    changed = None
    t0 = time.time()
    s = {}
    while time.time() - t0 < 900:
        s = ed.call(cmd='compile', op='status').get('job') or {}
        if changed is None and s.get('current') in ('vbsp', 'vvis', 'vrad'):
            t = before.decode('utf-8')
            k = t.rindex('}')
            open(a_vmt, 'wb').write((t[:k] + f'\t"$detail" "{b}"\n' + t[k:]).encode('utf-8'))
            changed = s.get('current')
        if s.get('exit') is not None or s.get('finished') or s.get('error'):
            break
        time.sleep(0.2)
    check(changed is not None, f'A\'s material on disk changed to name B while the build ran (during {changed})')
    check(s.get('exit') == 0, f'draft build with the game\'s compilers: exit {s.get("exit")} {s.get("error")}')
    lines = '\n'.join(s.get('lines') or [])
    check('tools++' not in lines.lower(), 'no tools++ in the build log')
finally:
    ed.stop()

bsp = W + '/out/rhtest/rhtest.bsp'
pak = bsp_pak_names(bsp)
mine = sorted(n for n in pak if 'mytex' in n)
print('packed own:', mine)
check(pak.get(f'materials/{a}.vmt') == before, 'the map carries A\'s material as it was when the build began')
check(f'materials/{a}.vtf' in pak, 'and its picture')
check(not any(b in n for n in pak), 'nothing of B went into the map')
check(a in bsp_texdata_names(bsp), 'compiled faces use A')
finish()
