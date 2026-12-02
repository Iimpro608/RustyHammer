"""«Ресурсы проекта», A1–A2 through real input: a picture dropped on the window becomes a material of the library
pack «Мои текстуры» through its card, paints a wall through «Сменить…», undoes byte-exactly, survives save and reopen, and is packed into the compiled
map (read back from the BSP pak and texdata). A ground picture with a second dropped picture becomes a blend the
terrain palette lists. Usage: assets_a2.py [scale]"""
import json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'a2_{str(scale).replace(".", "")}'
install_copy()
vmf = make_map()
root = os.path.dirname(vmf) + '/content'
shutil.rmtree(W + '/out', ignore_errors=True)
shutil.rmtree(W + '/packs', ignore_errors=True)
# a killed earlier run leaves an autosave whose «Несохранённая работа» window would cover the editor
shutil.rmtree(W + '/autosave', ignore_errors=True)
brick_png = png(f'{FILES}/Старый кирпич.png', 300, 200, brick)
grass_png = png(f'{FILES}/трава.png', 128, 128, grass)
dirt_png = png(f'{FILES}/земля.png', 128, 128, dirt)


def mid(r):
    return [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]


def made(ed, stem):
    """The library material (pictures become «Мои текстуры») whose file is <stem>.vmt: (name, vmt path)."""
    p = next((p for p in ed.assets(op='packs')['packs'] if p['name'] == 'Мои текстуры'), None)
    if not p:
        return None
    hits = glob.glob(p['dir'] + f'/materials/**/{stem}.vmt', recursive=True)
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


ed = Ed(tag, args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    ok, st = ed.try_call(cmd='assets', op='state')
    check(ok, f'assets command answers: {str(st)[:120]}')
    if not ok:
        finish()
    check(st['root'] and st['root'].replace('\\', '/').lower() == root.lower(), f'content folder beside the project: {st["root"]}')
    check(st['entries'] == [], 'empty to start with')

    ed.click('seg:Ресурсы', frames=6)
    check(ed.rect('res:add') is not None and ed.rect('res:reveal') is not None, 'tab shows «Добавить…» and «Показать в папке»')
    ed.shot('1_tab_empty')

    # «Показать в папке» in a hidden window only notes the folder
    ed.click('res:reveal', frames=4)
    try:
        rv = wait(lambda: ed.assets(op='state')['revealed'], 'reveal', timeout=5)
    except RuntimeError:
        rv = None
    check((rv or '').replace('\\', '/').lower() == root.lower(), f'reveal goes to the folder: {rv}')

    # the hover plate, then the drop
    ed.inp({'move': [700, 400]}, {'drag_file': brick_png}, frames=3)
    ed.shot('2_hover')
    ed.inp({'drop': brick_png}, frames=8)
    ed.wait_rect('card:create')
    st = ed.assets(op='state')
    check(len(st['cards']) == 1 and st['cards'][0]['title'] == 'Старый кирпич' and st['cards'][0]['usage'] == 'wall', f'card waits: {st["cards"]}')
    time.sleep(0.5)
    ed.settle(4)
    ed.shot('3_card')
    ed.click('card:use:wall')
    ed.click('card:create', frames=6)
    mat, vmt = wait(lambda: made(ed, 'staryy_kirpich'), 'material made')
    vtf = vmt[:-4] + '.vtf'
    st = ed.assets(op='state')
    check(os.path.isfile(vtf) and mat.startswith('mytex_'), f'vmt and vtf written into «Мои текстуры»: {mat}')
    v = open(vtf, 'rb').read(80)
    import struct
    w, h = struct.unpack_from('<HH', v, 16)
    check(v[:4] == b'VTF\0' and (w, h) == (256, 256) and struct.unpack_from('<I', v, 52)[0] == 13, f'VTF 7.2 DXT1 256x256: {w}x{h}')
    text = open(vmt, encoding='utf-8').read()
    check('LightmappedGeneric' in text and f'"$basetexture" "{mat}"' in text, 'LightmappedGeneric material')
    check(not st['cards'], 'card closed')
    ed.settle(10)
    ed.shot('4_tab_material')

    # a refused drop explains itself
    junk = f'{FILES}/readme.txt'
    open(junk, 'w').write('x')
    ed.drop(junk)
    st = ed.assets(op='state')
    check(st['last'] and st['last']['refused'] and 'readme.txt' in st['last']['refused'][0][0], f'a text file is refused with a reason: {st["last"]}')
    ed.settle(4)
    ed.shot('5_refused')
    if ed.rect('res:refused_ok'):
        ed.click('res:refused_ok')

    # save untouched, so undo can be compared with the file
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
    before = open(vmf, 'rb').read()
    check(b'staryy' not in before.lower(), 'saved file has no own material yet')

    # paint the +x wall with it: face tool, click the wall, «Сменить…», the own tile
    ed.call(cmd='camera', pos=[120, 256, 128], ang=[0, 0])
    ed.key('g', frames=6)
    view = ed.view()
    c = mid(view)
    ed.inp({'move': c}, frames=3)
    ed.inp({'click_at': c}, frames=4)
    fi = ed.call(cmd='face', op='info')
    check(fi.get('selected') == 1, f'a wall face is picked: {fi.get("faces")} {fi.get("material")}')
    ed.click('face:browse', frames=6)
    r = ed.wait_rect(f'mat:{mat}')
    ed.settle(6)
    ed.shot('6_browser_own')
    ed.click_at(*mid(r), frames=6)
    fi = ed.call(cmd='face', op='info')
    check((fi.get('material') or '').lower() == mat, f'the face has the own material: {fi.get("material")}')
    check(ed.unsaved() is True, 'painting is an unsaved change')
    ed.key('Escape', frames=4)
    ed.settle(8)
    ed.shot('7_painted')
    ed.ctrl('z')
    check((ed.call(cmd='face', op='info').get('material') or '').lower() == WALL.lower(), 'Ctrl+Z takes the old material back')

    # undo is byte-exact, redo brings it back
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved after undo')
    check(open(vmf, 'rb').read() == before, 'undo gives the saved file back byte for byte')
    ed.ctrl('y')
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved after redo')
    check(mat.upper() in open(vmf, encoding='utf-8', errors='replace').read().upper(), 'redo puts it back, the file names it')

    # ground: a picture for the ground, its second dropped onto the card
    ed.key('Escape', frames=2)
    ed.key('v', frames=4)
    ed.drop(grass_png)
    ed.wait_rect('card:use:ground')
    ed.click('card:use:ground', frames=4)
    ed.drop(dirt_png)
    st = ed.assets(op='state')
    check(st['cards'] and st['cards'][0]['usage'] == 'ground' and (st['cards'][0]['second'] or {}).get('image', '').endswith('земля.png'), f'second picture on the ground card: {st["cards"]}')
    ed.settle(6)
    ed.shot('8_ground_card')
    ed.click('card:create', frames=6)
    blend, bvmt = wait(lambda: made(ed, 'trava'), 'blend made')
    t = open(bvmt, encoding='utf-8').read()
    check('WorldVertexTransition' in t and f'"$basetexture2" "{blend}_b"' in t, 'blend material with both textures')
    pal = wait(lambda: (lambda p: p if any(x[0].lower() == blend for x in p['pairs']) else None)(ed.call(cmd='disp', op='palette')), 'palette has the blend', 10)
    check(True, f'terrain palette lists the blend {blend}')

    st = ed.assets(op='state')
    check(set(st['pack']) == {f'materials/{mat}.vmt', f'materials/{mat}.vtf'}, f'the build packs the used material only: {st["pack"]}')
    check(not [r for r in st['pack'] if 'trava' in r], 'the unused blend is not packed')
finally:
    ed.stop()

# save → reopen
ed = Ed(tag + 'r', args=[vmf], scale=scale)
try:
    ed.wait_loaded()
    st = ed.assets(op='state')
    check(set(st['pack']) == {f'materials/{mat}.vmt', f'materials/{mat}.vtf'} and not st['missing'], f'after reopening the material is still in use and found: {st["pack"]}')
    ed.click('seg:Ресурсы', frames=6)
    ed.settle(10)
    ed.shot('9_reopened')

    # the build dialog says what goes in, the build packs it
    tiles = [k for k in ed.rects() if 'Собрать' in k]
    ed.inp({'key': 'F9'}, frames=2) if not tiles else ed.click(tiles[0], frames=6)
    ed.wait_rect('build:go')
    r = ed.rect('build:own')
    check(r is not None, 'build dialog shows «Свои ресурсы»')
    ed.settle(4)
    ed.shot('10_build_dialog')
    if ed.rect('build:mode:draft'):
        ed.click('build:mode:draft')
    ed.click('build:go', frames=6)
    t0 = time.time()
    while time.time() - t0 < 900:
        s = ed.call(cmd='compile', op='status').get('job') or {}
        if s.get('exit') is not None or s.get('finished') or s.get('error'):
            break
        time.sleep(2)
    check(s.get('exit') == 0, f'build finished: exit {s.get("exit")} {s.get("error")}')
    ed.settle(6)
    ed.shot('11_build_done')
    bsp = W + '/out/rhtest/rhtest.bsp'
    if os.path.isfile(bsp):
        pak = bsp_pak_names(bsp)
        check(f'materials/{mat}.vmt' in pak and f'materials/{mat}.vtf' in pak, f'BSP pak has the material: {sorted(pak)[:8]}')
        check(pak.get(f'materials/{mat}.vtf') == open(vtf, 'rb').read(), 'packed texture is the project file byte for byte')
        td = bsp_texdata_names(bsp)
        check(mat in td, f'compiled faces use it: {sorted(td)}')
    else:
        check(False, 'no BSP')
finally:
    ed.stop()
finish()
