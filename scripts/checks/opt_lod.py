"""«Что тяжёлое» → «Модели» → «Сделать LOD», driven by real input at one display scale, on a small map with its own
project.

  the button is offered for static models without LOD that are big enough, not for small ones;
  «Собрать уровни» makes levels with fewer triangles each, the full level equal to the source, switch distances
  growing, a close view of every level and a view at every switch distance at its real size on screen;
  «Поставить на карту» puts the new model into the project's resources under a new name (the game folder gets
  nothing) and switches every copy in one undo step; Ctrl+Z gives the map back byte for byte, Ctrl+Y makes it again;
  saved and opened again the copies stand with the new model, now listed with its LOD;
  the editor's draft build packs the new model into the map and the static props use it.

usage: python opt_lod.py [scale]"""
import json, os, shutil, struct, sys, time
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import assetslib as A
from assetslib import check

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'lod{int(scale * 10)}'
A.W = A.SB + '/sblod'
A.SHOTS, A.MAPS, A.FILES = A.W + '/shots', A.W + '/maps', A.W + '/files'
A.BUILT = A.SB + '/opttarget/release/rusty-hammer.exe'
A.EXE = A.W + '/bin/wflod.exe'
GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod'
A.install_copy(A.BUILT)

SOUP = 'models/props_lab/soupprep.mdl'      # 484 triangles, no LOD
AWNING = 'models/props_c17/awning001a.mdl'  # 314 triangles, no LOD
PILLAR = 'models/props_debris/building_brokenpillar001e.mdl'  # 176: too small to gain


def prop(i, model, x, y, cls='prop_static'):
    return f'entity\n{{\n\t"id" "{i}"\n\t"classname" "{cls}"\n\t"model" "{model}"\n\t"origin" "{x} {y} 0"\n\t"angles" "0 {i * 37 % 360} 0"\n}}\n'


extra = ''.join(prop(200 + k, SOUP, 80 + 90 * k, 120) for k in range(5))
extra += ''.join(prop(210 + k, AWNING, 100 + 140 * k, 300) for k in range(3))
extra += ''.join(prop(220 + k, PILLAR, 120 + 200 * k, 440, 'prop_dynamic') for k in range(2))
vmf = A.make_map('lodtest', extra)
root = os.path.dirname(vmf) + '/content'
before_game = {p for p in os.listdir(GAME + '/models')} if os.path.isdir(GAME + '/models') else set()


def models(e):
    return e.call(cmd='opt', op='models', top=20)


def wait(e, pred, what, timeout=300):
    t0 = time.time()
    while time.time() - t0 < timeout:
        m = models(e)
        if pred(m):
            return m
        time.sleep(0.5)
    raise RuntimeError(f'timed out: {what}')


def snap(e, name):
    p = f'{A.W}/{tag}_{name}.vmf'
    if os.path.exists(p):
        os.remove(p)
    e.call(cmd='save', path=p)
    return open(p, 'rb').read()


def row_of(m, model):
    for k, r in enumerate(m['rows']):
        if r['model'] == model:
            return k, r
    return None, None


def copies_of(text, model):
    return text.count(f'"model" "{model}"')


def open_heavy(e):
    """«Ещё» → «Что тяжёлое»; at a large UI scale the item sits below the fold, the wheel brings it up."""
    e.click('tool:Ещё', frames=6)
    for _ in range(8):
        r = e.wait_rect('more:view.heavy')
        if r[3] < 850:
            break
        a = e.wait_rect('more:tool.light')
        e.inp({'move': [(a[0] + a[2]) / 2, (a[1] + a[3]) / 2]}, {'wheel': -4}, frames=6)
    e.click('more:view.heavy', frames=8)


# at 1.5 a 1600×900 window cuts the «Ещё» list off below «Что тяжёлое» (no scrolling there): a 1440p screen
SIZE = '2560x1440' if scale > 1.2 else None
e = A.Ed(tag, args=[vmf], scale=scale, size=SIZE)
made = None
try:
    e.wait_loaded()
    e.key('Escape', frames=6)
    t0 = snap(e, 't0')
    open_heavy(e)
    e.click('opt:part:models', frames=8)
    m = wait(e, lambda m: m.get('ready') and m.get('rows'), 'models listed', 60)
    can = set(m.get('lod_can') or [])
    check(SOUP in can and AWNING in can and PILLAR not in can, f'«Сделать LOD» offered for the models without LOD and enough triangles: {sorted(can)}')
    k, r = row_of(m, SOUP)
    check(r is not None and r['lods'] == 1 and r['tris_one'] == 484, f'soupprep listed without LOD: {r}')
    e.click(f'opt:model:{k}:lod', frames=8)
    m = models(e)
    check((m.get('lod') or {}).get('src') == SOUP, 'the LOD panel opens for that model')
    check(True, 'shot ' + e.shot('1_panel'))

    t_make = time.time()
    e.click('opt:lod:make', frames=8)
    m = wait(e, lambda m: (m.get('lod') or {}).get('made') is not None, 'levels made', 600)
    made = m['lod']['made']
    sec = time.time() - t_make
    check('error' not in made, f'levels made in {sec:.0f} s: {made.get("error")}')
    lv = made.get('levels', [])
    tris = [x['tris'] for x in lv]
    check(len(lv) >= 2 and tris[0] == 484 and all(tris[i] > tris[i + 1] for i in range(len(tris) - 1)), f'full level equals the source, each next has fewer triangles: {tris}')
    units = [x['units'] for x in lv[1:]]
    check(all(units[i] < units[i + 1] for i in range(len(units) - 1)) and units[0] > 0, f'switch distances grow: {units} units')
    check(made['model'].startswith('models/rh_') and '/lod/' in made['model'] and made['model'] != SOUP, f'new name in the project folder: {made["model"]}')
    pics = [x['close'] for x in lv] + [x['at'] for x in lv[1:]]
    check(all(os.path.isfile(p) for p in pics), f'{len(pics)} views made')
    try:
        from PIL import Image
        sizes = [(Image.open(x['at']).size, x['px']) for x in lv[1:]]
        check(all(abs(h - px) <= 1 for (w, h), px in sizes), f'views at the switch are as big as the model on screen: {sizes}')
    except ImportError:
        print('  (no PIL: view sizes not read)')
    ui = e.call(cmd='ui')['rects']
    shown = [n for n in ui if n.startswith('opt:lod:close:') or n.startswith('opt:lod:at:')]
    check(len(shown) >= len(lv), f'the panel shows the views: {sorted(shown)}')
    check(True, 'shot ' + e.shot('2_made'))
    check(not os.path.exists(f'{root}/{made["model"]}'), 'nothing in the project before «Поставить на карту»')

    u = e.call(cmd='status')['undo']
    e.click('opt:lod:apply', frames=12)
    m = wait(e, lambda m: m.get('ready') and m.get('lod') is None and m.get('note'), 'applied', 60)
    u2 = e.call(cmd='status')['undo']
    check(u2 == u + 1, f'one undo step ({u} -> {u2}): {m.get("note")}')
    base = made['model'][:-4]
    has_phy = 'models/props_lab/soupprep.phy' in A.Vpk(f'{A.HL2}/hl2_misc_dir.vpk').files
    parts = ('mdl', 'vvd', 'dx90.vtx') + (('phy',) if has_phy else ())
    files = [f'{root}/{base}.{x}' for x in parts]
    check(all(os.path.isfile(f) for f in files) and os.path.isfile(f'{root}/{base}.phy') == has_phy, f'model files in the project folder: {parts}')
    after_game = {p for p in os.listdir(GAME + '/models')} if os.path.isdir(GAME + '/models') else set()
    check(after_game == before_game and not any(n.startswith('rh_') for n in after_game), 'nothing new in the game folder')
    k2, r2 = row_of(m, made['model'])
    check(r2 is not None and r2['copies'] == 5 and r2['lods'] == len(lv), f'the list shows the new model with {len(lv) - 1} LOD: {r2}')
    check(row_of(m, SOUP)[1] is None, 'no copy uses the old model')
    t1 = snap(e, 't1')
    check(copies_of(t1.decode(), made['model']) == 5 and copies_of(t1.decode(), SOUP) == 0 and copies_of(t1.decode(), AWNING) == 3, 'the five copies switched, others untouched')
    check(True, 'shot ' + e.shot('3_applied'))

    e.key('Escape', frames=4)
    e.ctrl('z')
    check(snap(e, 't2') == t0, 'Ctrl+Z gives the map back byte for byte')
    e.ctrl('y')
    check(snap(e, 't3') == t1, 'Ctrl+Y makes it again, byte for byte')
    e.ctrl('s', frames=20)
    time.sleep(1)
    check(not e.unsaved(), 'saved')
finally:
    e.stop()

if made and 'error' not in made:
    e = A.Ed(tag + 'r', args=[vmf], scale=scale, size=SIZE)
    try:
        e.wait_loaded()
        e.key('Escape', frames=6)
        r = e.call(cmd='opt', op='models', open=True, models=True, top=20)
        r = wait(e, lambda m: m.get('ready') and m.get('rows'), 'models after reopen', 60)
        k, row = row_of(r, made['model'])
        check(row is not None and row['copies'] == 5 and row['lods'] == len(made['levels']) and row['ok'], f'reopened: copies stand with the new model and its LOD: {row}')
        st = e.call(cmd='compile', op='start', mode='draft')
        t0 = time.time()
        while time.time() - t0 < 600:
            j = e.call(cmd='compile', op='status')['job'] or {}
            if not j.get('running', True):
                break
            time.sleep(1)
        check(j.get('exit') == 0, f'draft build of the map: exit {j.get("exit")} {j.get("error")}')
        bsp = (j.get('finished') or {}).get('out')
        if bsp and os.path.isfile(bsp):
            props = A.bsp_static_props(bsp)
            pak = A.bsp_pak_names(bsp)
            want = {f'{base}.{x}' for x in parts}
            check(props.count(made['model']) == 1 and SOUP not in props, f'static prop names: {props}')
            check(want <= set(pak), f'the map carries the new model: {sorted(n for n in pak if "/lod/" in n)}')
    finally:
        e.stop()
A.finish()
