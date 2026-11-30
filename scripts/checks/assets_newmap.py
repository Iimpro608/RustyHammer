"""What a beginner can do on a map made by «Новая карта», through input: the catalogue offers the game's own models
with Russian names (a search for «бочка» and «стол» finds them), a barrel goes in from it; «Растения» has the kit
«Лес» on a map with no trees of its own and a stroke plants standard trees; a catalogue click while the brush is in
hand puts the model on the brush instead of switching to «Поставить»; «Заселить» plans and lays a forest edge;
save → reopen keeps it all. With `stock` the packs' catalogue cannot be built (no palette scripts) and the same must
still work from the game's own models. Usage: assets_newmap.py [scale] [stock]"""
import glob, json, os, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
import nmlib  # noqa: E402
from nmlib import Ed, check, finish  # noqa: E402

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
stock_only = 'stock' in sys.argv[2:]
tag = f'anm{"s" if stock_only else ""}{int(scale * 10)}'
SB = nmlib.SB
nmlib.W = W = SB + '/sbassets/nm' + ('s' if stock_only else '')
nmlib.SHOTS = W + '/shots'
nmlib.MAPS = MAPS = W + '/maps'
nmlib.EXE = W + '/bin/wfanm.exe'
shutil.rmtree(MAPS, ignore_errors=True)
shutil.rmtree(W + '/lad', ignore_errors=True)
# a killed earlier run leaves an autosave whose «Несохранённая работа» window would cover the editor
shutil.rmtree(W + '/autosave', ignore_errors=True)
for f in ('settings.json', 'prefs.json'):
    if os.path.exists(f'{W}/{f}'):
        os.remove(f'{W}/{f}')
nmlib.install_copy(SB + '/assetstarget/release/rusty-hammer.exe')
extra = {}
if stock_only:
    os.makedirs(W + '/no_tools', exist_ok=True)
    extra['WF_EDITS_PY'] = W + '/no_tools/edits.py'


def tool(ed):
    return ed.ui().get('tool')


def search(ed, text):
    ed.inp({'key_down': 'Control'}, {'key': 'f'}, {'key_up': 'Control'}, {'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': text}, frames=20)
    ed.settle(10)


def first_model(ed, timeout=20):
    t0 = time.time()
    while time.time() - t0 < timeout:
        if ed.rect('model:0'):
            return True
        ed.settle(6)
    return False


def tile_point(ed):
    """The top of the first tile; the right panel is scrolled the way a hand does it when the list starts below the window."""
    r = ed.rect('model:0')
    u = ed.ui()
    z = u.get('zoom') or 1
    bottom = u['view_rect'][3]
    for _ in range(12):
        if r[1] + 30 * z < bottom:
            break
        ed.inp({'move': [r[0] + 10, bottom - 60]}, {'wait': 2}, {'wheel': -3}, {'wait': 4}, frames=6)
        r = ed.rect('model:0')
    return [(r[0] + r[2]) / 2, min((r[1] + r[3]) / 2, r[1] + 20 * z)]


def click_tile(ed):
    ed.click_at(*tile_point(ed), frames=8)


def hover_name(ed):
    c = tile_point(ed)
    ed.inp({'move': [c[0] + 1, c[1]]}, {'move': c}, frames=4)
    for _ in range(20):
        ed.settle(10)
        if ed.rect('tip:model'):
            return True
    return False


def props(ed, cls=None):
    out = []
    for e in ed.call(cmd='list').get('entities', []):
        if (e.get('model') or '').endswith('.mdl') and (cls is None or e.get('class') == cls):
            out.append(e)
    return out


def wait_catalogue(ed, timeout=240):
    t0 = time.time()
    while time.time() - t0 < timeout:
        c = ed.call(cmd='status').get('catalog') or {}
        if c.get('ready'):
            return c
        time.sleep(0.5)
    return {}


ed = Ed(tag, scale=scale, extra_env=extra)
vmf = None
try:
    ed.settle(10)
    ed.click('start:new', frames=6)
    ed.click('newmap:size:small')
    ed.click('newmap:create', frames=6)
    ed.wait_loaded()
    vmf = ed.app().get('map')
    if ed.ui().get('tour') is not None:
        ed.key('Escape', frames=6)
    c = wait_catalogue(ed)
    check(c.get('ready'), f'the catalogue is ready: {c}')
    check(bool(c.get('stock_only')) == stock_only, f'packs catalogue {"not built, standard models only" if stock_only else "built"}: {c}')
    check((c.get('stock') or 0) >= 60 if stock_only else True, f'standard models offered: {c.get("stock")}')
    ed.call(cmd='camera', pos=[0, -1400, 900], ang=[35, 90])
    ed.settle(20)

    # «Вещи» → «Поставить»: the game's barrel by its Russian name
    ed.key('Escape', frames=3)
    ed.click('group:things', frames=6)
    ed.click('tool:Поставить', frames=6)
    search(ed, 'бочка')
    check(first_model(ed), 'a search for «бочка» finds a model')
    if ed.rect('model:0'):
        tip = hover_name(ed)
        ed.shot('1_barrel_search')
        check(tip, 'the model card shows on hover')
        click_tile(ed)
        t = tool(ed)
        check(isinstance(t, str) and ('drum' in t or 'barrel' in t), f'the barrel is in hand: {t}')
        v = ed.ui()['view_rect']
        z = ed.ui().get('zoom') or 1
        at = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
        ed.inp({'move': at}, {'wait': 6}, frames=4)
        ed.shot('1b_before_click')
        ed.inp({'click': 'left'}, frames=10)
        t0 = time.time()
        while time.time() - t0 < 5 and not [p for p in props(ed) if 'drum' in p['model'] or 'barrel' in p['model']]:
            ed.settle(6)
        got = [p for p in props(ed) if 'drum' in p['model'] or 'barrel' in p['model']]
        check(len(got) == 1, f'one barrel placed: {[(p["class"], p["model"]) for p in got]}')
        if got:
            check(got[0]['class'] == 'prop_physics', f'it goes in as prop_physics (prop_data without allowstatic): {got[0]["class"]}')
    search(ed, 'стол')
    check(first_model(ed), 'a search for «стол» finds a model')
    ed.shot('2_table_search')
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)

    # «Растения»: «Лес» works on a map without trees of its own
    ed.click('group:things', frames=6)
    ed.click('tool:Растения', frames=8)
    r = ed.wait_rect('foliage:preset:forest')
    ed.shot('3_foliage_card')
    ed.click('foliage:preset:forest', frames=6)
    u = ed.ui()
    fol = u.get('foliage') or {}
    models = fol.get('models') or []
    check(len(models) >= 3 and all('props_foliage' in m for m in models), f'«Лес» fills the brush with standard trees: {models}')
    before = len(props(ed, 'prop_static'))
    v = u['view_rect']
    z = u.get('zoom') or 1
    # view_rect is in window pixels already
    a, b = [v[0] + (v[2] - v[0]) * 0.3, v[1] + (v[3] - v[1]) * 0.45], [v[0] + (v[2] - v[0]) * 0.7, v[1] + (v[3] - v[1]) * 0.45]
    ed.inp({'move': a}, {'wait': 4}, {'press': 'left'}, *[{'move': [a[0] + (b[0] - a[0]) * k / 24, a[1] + (b[1] - a[1]) * k / 24]} for k in range(25)], {'wait': 4}, {'release': 'left'}, frames=12)
    planted = [p for p in props(ed, 'prop_static') if 'props_foliage' in p['model']]
    check(len(planted) > before and len(planted) >= 2, f'a stroke plants standard trees: {len(planted)}')
    hist = (ed.call(cmd='history') or {}).get('undo', [])
    check(any('Растения' in str(h) for h in hist[-3:]), f'the stroke is one «Растения» step: {hist[-3:]}')
    ed.settle(20)
    ed.shot('4_planted')

    # a catalogue click with the brush in hand goes on the brush
    search(ed, 'куст')
    check(first_model(ed), 'a search for «куст» finds a model')
    if ed.rect('model:0'):
        n0 = len((ed.ui().get('foliage') or {}).get('models') or [])
        click_tile(ed)
        t = tool(ed)
        n1 = len((ed.ui().get('foliage') or {}).get('models') or [])
        check(t in ('foliage', 'Foliage') or (isinstance(t, str) and 'oliage' in t), f'«Растения» stays in hand: {t}')
        check(n1 == n0 + 1, f'the clicked model joins the brush: {n0} -> {n1}')
        ed.shot('5_click_to_brush')

    # «Заселить»: a forest edge on the whole map
    ed.click('foliage:populate', frames=8)
    ed.click('populate:area:map', frames=8)
    t0 = time.time()
    while time.time() - t0 < 60 and not ed.rect('populate:summary'):
        ed.settle(10)
    check(ed.rect('populate:summary') is not None, '«Заселить» plans on the new map')
    ed.shot('6_populate_plan')
    n0 = len(props(ed, 'prop_static'))
    if ed.rect('populate:apply'):
        ed.click('populate:apply', frames=10)
        t0 = time.time()
        while time.time() - t0 < 120 and not ed.rect('populate:applied'):
            ed.settle(10)
    n1 = len(props(ed, 'prop_static'))
    check(n1 > n0, f'«Применить» lays plants: {n0} -> {n1}')
    ed.settle(20)
    ed.shot('7_populated')
    if ed.rect('populate:close'):
        ed.click('populate:close', frames=6)

    # save → reopen
    count = len(props(ed))
    ed.inp({'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    t0 = time.time()
    while ed.call(cmd='status').get('unsaved') is not False and time.time() - t0 < 30:
        time.sleep(0.2)
    check(ed.call(cmd='status').get('unsaved') is False, 'saved')
finally:
    ed.stop()

if vmf:
    ed = Ed(tag + 'r', args=(vmf,), scale=scale, extra_env=extra)
    try:
        ed.wait_loaded()
        again = len(props(ed))
        check(again == count, f'reopened, the same models: {again} vs {count}')
        t = open(vmf, encoding='utf-8').read()
        check('models/props_c17/oildrum001.mdl' in t.lower() or 'barrel' in t.lower(), 'the barrel is in the file')
        # the lesson's last step: «Собрать» → «Черновик» → «Собрать»
        ed.click('tool:Собрать', frames=10)
        ed.click('build:mode:draft', frames=4)
        ed.click('build:go', frames=10)
        job = {}
        t0 = time.time()
        while time.time() - t0 < 900:
            job = ed.call(cmd='compile', op='status').get('job') or {}
            if job and not job.get('running', True):
                break
            time.sleep(1)
        check(job.get('exit') == 0, f'the map builds: {({k: job.get(k) for k in ("mode", "exit", "why")})}')
        bsps = glob.glob(W + '/out/**/*.bsp', recursive=True)
        if bsps:
            from assetslib import bsp_static_props, bsp_lump
            bsp = max(bsps, key=os.path.getmtime)
            sp = bsp_static_props(bsp)
            trees = [m for m in sp if 'props_foliage' in m]
            # the lump's model list: one name per model, not per prop
            check(len(trees) >= 6, f'the planted standard trees and bushes are static props in the BSP: {len(trees)} models of {len(sp)}')
            ents_text = bsp_lump(open(bsp, 'rb').read(), 0).decode('latin1').lower()
            check('oildrum001' in ents_text, 'the barrel is in the BSP as an entity (vbsp did not drop it)')
        else:
            check(False, f'a BSP in {W}/out')
    finally:
        ed.stop()
finish()
