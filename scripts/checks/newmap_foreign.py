"""Foreign maps: every VMF made outside this editor that the disk has (Hammer examples of the game, the VMF crate's
samples, decompiled community maps, Hammer-saved project maps) is copied into the sandbox, read as text for what it
holds, opened through the control port, saved untouched (must be byte for byte the file) and saved after one point
entity and one world brush were changed (everything outside those two must stay byte for byte).
Usage: newmap_foreign.py [list-file]   (default: the built-in list; results in <sandbox>/foreign/report.json)"""
import collections, difflib, json, os, re, shutil, sys, time

sys.path.insert(0, os.path.dirname(__file__))
from nmlib import *  # noqa: F401,F403

HOME = os.path.expanduser('~').replace('\\', '/')
REG = HOME + '/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f'
GS = 'C:/Users/user/Desktop/gmod-server'
GAME = 'C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod/gamemodes/terrortown/mapexamples'
SOURCES = [
    ('ttt_traitorcheck', 'Hammer, пример игры', GAME + '/ttt_traitorcheck.vmf'),
    ('ttt_traps', 'Hammer, пример игры', GAME + '/ttt_traps.vmf'),
    ('ttt_weaponcheck', 'Hammer, пример игры', GAME + '/ttt_weaponcheck.vmf'),
    ('crate_complex', 'образец source-vmf', REG + '/source-vmf-0.6.1/vmf_examples/complex.vmf'),
    ('crate_displacements', 'образец source-vmf', REG + '/source-vmf-0.6.1/vmf_examples/displacements.vmf'),
    ('crate_valid', 'образец source-vmf', REG + '/source-vmf-0.6.1/vmf_examples/valid.vmf'),
    ('crate_instances_root', 'образец source-vmf', REG + '/source-vmf-0.6.1/vmf_examples/instances/maps/root.vmf'),
    ('crate_instance_tower', 'образец source-vmf', REG + '/source-vmf-0.6.1/vmf_examples/instances/maps/instances/tower.vmf'),
    ('kv_smoll', 'образец source-kv', REG + '/source-kv-0.6.1/examples/data/smoll.vmf'),
    ('crate_invalid', 'образец source-vmf (битый)', REG + '/source-vmf-0.6.1/vmf_examples/invalid.vmf'),
    ('crate_empty', 'пустой файл', REG + '/source-vmf-0.6.1/vmf_examples/empty.vmf'),
    ('ruins_camp_prefab', 'заготовка Hammer', GS + '/maps_src/bremergard/ruins_camp_prefab.vmf'),
    ('nodraw_material_test', 'Hammer, проба', GS + '/AAA_docs/world_refresh_2026_10_28/nodraw_material_test.vmf'),
    ('wildwest2_mines_d', 'декомпиляция BSPSource', GS + '/maps_src/bremergard/release_duskfall/inputs/mines/maps/gm_wildwest2_mines_d.vmf'),
    ('ruined_forest_temple_d', 'декомпиляция BSPSource', GS + '/maps_src/bremergard/release_duskfall/inputs/temple/maps/rp_ruined_forest_temple_d.vmf'),
    ('bremergard_decompiled', 'декомпиляция BSPSource', GS + '/maps_src/bremergard/backups/rp_bremergard_df_decompiled.vmf'),
    ('rp_duskfall', 'сохранено Hammer++', GS + '/maps_src/bremergard/release_duskfall/rp_duskfall.vmf'),
    ('duskfall_limits_m', 'генератор, строка-комментарий //', GS + '/AAA_docs/duskfall_limits_1127/runs/full/m.vmf'),
]

# point entities the editor draws with their own icon (names.rs icon_of); the rest without a model are generic
ICONED = {'light', 'light_dynamic', 'light_spot', 'point_spotlight', 'light_environment', 'env_fire', 'ambient_generic',
          'env_soundscape', 'env_soundscape_triggerable', 'env_soundscape_proxy', 'env_sprite', 'env_glow', 'env_lightglow',
          'info_player_start', 'info_player_deathmatch', 'move_rope', 'keyframe_rope', 'env_fog_controller', 'sky_camera',
          'env_smokestack', 'info_particle_system', 'env_steam'}

OUT = W + '/foreign'


def analyse(raw):
    """What the file holds, read the way Hammer writes it."""
    a = {'bytes': len(raw), 'crlf': raw.count(b'\r\n'), 'lf': raw.count(b'\n')}
    try:
        text = raw.decode('utf-8')
        a['utf8'] = True
    except UnicodeDecodeError:
        text = raw.decode('latin-1')
        a['utf8'] = False
    a['bom'] = raw.startswith(b'\xef\xbb\xbf')
    top = collections.Counter()
    classes = collections.Counter()
    generic = collections.Counter()
    powers = collections.Counter()
    vis_refs = 0
    groups = 0
    hidden = 0
    cordons = 0
    stack = []
    name = None
    ent = None
    solids = 0
    for line in text.splitlines():
        t = line.strip()
        if t == '{':
            stack.append(name or '')
            if len(stack) == 1:
                top[name or '?'] += 1
            if stack[-1] == 'entity' and len(stack) == 1:
                ent = {}
            if stack[-1] == 'solid':
                solids += 1
            if stack[-1] == 'hidden':
                hidden += 1
            if stack[-1] == 'group' and len(stack) == 2:
                groups += 1
            if stack[-1] == 'cordon' and len(stack) <= 2:
                cordons += 1
            name = None
            continue
        if t == '}':
            if stack and stack[-1] == 'entity' and len(stack) == 1 and ent is not None:
                c = ent.get('classname', '?').lower()
                classes[c] += 1
                if not ent.get('_solid') and 'model' not in ent and c not in ICONED and c != 'worldspawn':
                    generic[c] += 1
                ent = None
            if stack:
                stack.pop()
            continue
        m = re.match(r'"([^"]*)"\s+"([^"]*)"', t)
        if m:
            k, v = m.group(1), m.group(2)
            if ent is not None and len(stack) == 1:
                ent.setdefault(k.lower(), v)
            if k == 'power' and stack and stack[-1] == 'dispinfo':
                powers[v] += 1
            if k == 'visgroupid' and stack and stack[-1] == 'editor':
                vis_refs += 1
            continue
        if t:
            name = t
            if ent is not None and t == 'solid':
                ent['_solid'] = True
    a['top'] = dict(top)
    a['entities'] = sum(classes.values())
    a['solids'] = solids
    a['disp_powers'] = dict(powers)
    a['visgroups'] = len(re.findall(r'^\t+visgroup\s*$', text, re.M))
    a['visgroup_refs'] = vis_refs
    a['groups'] = groups
    a['hidden'] = hidden
    a['instances'] = classes.get('func_instance', 0)
    a['overlays'] = classes.get('info_overlay', 0)
    a['decals'] = classes.get('infodecal', 0)
    # Hammer writes an empty cordons block into every map; only the frames inside it count.
    a['cordons'] = cordons
    a['generic'] = dict(generic.most_common())
    a['classes'] = len(classes)
    return a


def changed_outside(before, after, keep):
    """Pieces of `before` outside the line ranges in `keep` that are not found in `after`, in order, as they were.
    A plain search, not a diff: the decompiled maps are millions of lines."""
    keep = sorted(k for k in keep if k[1] > k[0])
    pieces, at = [], 0
    for a, b in keep:
        pieces.append(''.join(before[at:a]))
        at = b
    pieces.append(''.join(before[at:]))
    text = ''.join(after)
    bad = []
    if not text.startswith(pieces[0]):
        bad.append(('start', pieces[0][:80]))
    if not text.endswith(pieces[-1]):
        bad.append(('end', pieces[-1][:80]))
    j = len(pieces[0])
    for p in pieces[1:-1]:
        k = text.find(p, j)
        if k < 0:
            bad.append(('missing', p[:80]))
            continue
        j = k + len(p)
    if len(keep) == 0 and text != pieces[0]:
        bad.append(('extra', text[len(pieces[0]):][:80]))
    return bad


def block_lines(lines, start_pat, id_value):
    """Line range of the block whose `"id" "<id_value>"` follows a `start_pat` line."""
    for k, l in enumerate(lines):
        if l.strip() == f'"id" "{id_value}"' and k >= 2 and lines[k - 2].strip() == start_pat:
            depth, j = 0, k - 1
            while j < len(lines):
                s = lines[j].strip()
                depth += (s == '{') - (s == '}')
                if depth == 0:
                    return (k - 2, j + 1)
                j += 1
    return None


def run(sel):
    os.makedirs(OUT, exist_ok=True)
    rows = []
    install_copy()
    e = Ed('nmfor' + ('15' if os.environ.get('NM_SCALE') == '1.5' else ''), scale=float(os.environ.get('NM_SCALE', '1.0')))
    try:
        e.settle(10)
        for key, kind, src in sel:
            r = {'key': key, 'kind': kind, 'src': src}
            rows.append(r)
            if not os.path.exists(src):
                r['error'] = 'нет файла'
                continue
            d = f'{OUT}/{key}'
            shutil.rmtree(d, ignore_errors=True)
            os.makedirs(d)
            mine = f'{d}/{key}.vmf'
            shutil.copyfile(src, mine)
            raw = open(mine, 'rb').read()
            r.update(analyse(raw))
            t0 = time.time()
            ok, res = e.try_call(cmd='app', op='open', path=mine, force=True)
            if not ok:
                r['opens'] = False
                r['error'] = str(res)[:200]
                continue
            st, a = {}, {}
            while time.time() - t0 < 600:
                a = e.app()
                ok, st = e.try_call(cmd='status')
                here = (a.get('map') or '').replace('\\', '/').lower() == mine.lower()
                if here and ok and st.get('loaded') and not a.get('start_screen'):
                    break
                if a.get('start_screen') and time.time() - t0 > 5:
                    break
                time.sleep(0.5)
            r['open_s'] = round(time.time() - t0, 1)
            r['opens'] = bool(st.get('loaded')) and (a.get('map') or '').replace('\\', '/').lower() == mine.lower()
            if not r['opens']:
                r['error'] = str(a.get('error') or a.get('message') or a.get('last_error') or 'не открылась')[:200]
                continue
            r['ed_entities'] = e.call(cmd='list', limit=1).get('total')
            fo = e.call(cmd='foreign')
            r['note'] = {i['key']: i['count'] for i in fo['items']}
            r['note_ms'] = fo.get('scan_ms')
            r['vg_editor'] = len(e.call(cmd='visgroups')['groups'])
            same = f'{d}/same.vmf'
            ok, sv = e.try_call(cmd='save_as', path=same)
            if not ok or not os.path.exists(same):
                r['save_same'] = 'не сохранилось: ' + str(sv)[:120]
            else:
                r['save_same'] = open(same, 'rb').read() == raw
            # one point entity and one world brush changed
            pts = e.call(cmd='list', limit=20).get('entities') or []
            pid = next((p['id'] for p in pts if p.get('origin') is not None), None)
            bid = None
            m = re.search(rb'world\s*\{.*?solid\s*\{\s*"id" "(\d+)"', raw, re.S)
            if m:
                bid = int(m.group(1))
            if pid is None and bid is None:
                r['save_edit'] = 'нечего менять'
                continue
            if pid is not None:
                e.call(cmd='move', ids=[pid], delta=[16, 0, 0])
            if bid is not None:
                ok, b = e.try_call(cmd='brush', op='select', brush=bid)
                if ok:
                    e.call(cmd='brush', op='take_along', on=False)
                    e.try_call(cmd='brush', op='move', delta=[0, 0, 16])
            ed_path = f'{d}/edited.vmf'
            e.try_call(cmd='save_as', path=ed_path)
            if not os.path.exists(ed_path):
                r['save_edit'] = 'не сохранилось'
                continue
            before = raw.decode('utf-8', 'replace').splitlines(keepends=True)
            after = open(ed_path, 'rb').read().decode('utf-8', 'replace').splitlines(keepends=True)
            keep = []
            if pid is not None:
                keep.append(block_lines(before, 'entity', pid) or (0, 0))
            if bid is not None:
                keep.append(block_lines(before, 'solid', bid) or (0, 0))
            bad = changed_outside(before, after, keep)
            r['save_edit'] = True if not bad else f'{len(bad)} чужих правок: {bad[:2]}'
            r['edit'] = {'entity': pid, 'brush': bid}
            e.call(cmd='brush', op='clear') if bid is not None else None
    finally:
        e.stop()
    json.dump(rows, open(f'{OUT}/report.json', 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
    return rows


def table(rows):
    cols = ['файл', 'откуда', 'МБ', 'открылась', 'с', 'сущн. файл → редактор', 'без правок = файл', 'правка задела только своё',
            'степени рельефа', 'visgroups (ссылок)', 'слоёв Hammer в редакторе', 'инстансы', 'наложения/наклейки', 'кордоны',
            'hidden', 'группы', 'общий значок', 'записка «неизвестное»']
    print('| ' + ' | '.join(cols) + ' |')
    print('|' + '---|' * len(cols))
    for r in rows:
        gen = ', '.join(f'{k}×{v}' for k, v in list((r.get('generic') or {}).items())[:4])
        note = ', '.join(f'{k}×{v}' for k, v in list((r.get('note') or {}).items())[:6])
        opens = r.get('opens', '—') if 'error' not in r else 'нет: ' + str(r['error'])[:60]
        cells = [r['key'], r['kind'], f"{r.get('bytes', 0) / 1e6:.2f}", opens, r.get('open_s', ''),
                 f"{r.get('entities', '')} → {r.get('ed_entities', '')}", r.get('save_same', ''), r.get('save_edit', ''),
                 r.get('disp_powers', ''), f"{r.get('visgroups', '')} ({r.get('visgroup_refs', '')})", r.get('vg_editor', ''),
                 r.get('instances', ''), f"{r.get('overlays', '')}/{r.get('decals', '')}", r.get('cordons', ''),
                 r.get('hidden', ''), r.get('groups', ''), gen, note]
        print('| ' + ' | '.join(str(x) for x in cells) + ' |')


def failures(rows):
    bad = []
    for r in rows:
        if r.get('opens') is not True:
            continue
        if r.get('save_same') is not True:
            bad.append(f"{r['key']}: без правок не тот же файл ({r.get('save_same')})")
        if r.get('save_edit') not in (True, 'нечего менять'):
            bad.append(f"{r['key']}: правка задела чужое ({r.get('save_edit')})")
        if r.get('visgroups') and r.get('vg_editor') != r.get('visgroups'):
            bad.append(f"{r['key']}: visgroups {r.get('visgroups')} в файле, {r.get('vg_editor')} в «Слоях»")
        unknown = sum(r.get(k) or 0 for k in ('instances', 'hidden', 'groups'))
        if set(r.get('note') or {}) & {'overlay', 'decal'}:
            bad.append(f"{r['key']}: знакомые редактору наклейки попали в список неизвестного")
        if unknown and not r.get('note'):
            bad.append(f"{r['key']}: есть неизвестное, записки нет")
    return bad


if __name__ == '__main__':
    sys.stdout.reconfigure(encoding='utf-8')
    rows = json.load(open(OUT + '/report.json', encoding='utf-8')) if '--table' in sys.argv else run(SOURCES)
    table(rows)
    bad = failures(rows)
    for b in bad:
        print('FAIL', b)
    print('OK' if not bad else f'{len(bad)} FAIL')
    sys.exit(1 if bad else 0)
