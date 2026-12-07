"""Regression checks for edit gestures:
1. Surface highlights in Faces clear on Escape and on leaving Faces (shortcut or UI strip) while keeping
   object selection intact; Escape after leaving clears object selection; modal Escape is not stolen.
2. Horizontal drags of existing elevated props and multi-selections/groups keep each starting world Z and
   all relative offsets/heights (including repeated drag and undo), preserve grid snapping, and apply
   explicit vertical deltas when dragging along Z.
3. Ordinary Select allows selecting blocks/solids and prop entities together via Shift+click and rectangle
   frame, supports Ctrl+G, Ctrl+C/Ctrl+V, rigid drag, undo, and save/reopen without double-acting.

usage: ux_edit_gestures.py [scale ...]   (default: 1.0 1.25; each scale uses its own sandbox)
"""
import math
import os
import shutil
import sys
import time

for _stream in (sys.stdout, sys.stderr):
    if _stream is not None and hasattr(_stream, 'reconfigure'):
        _stream.reconfigure(encoding='utf-8', errors='replace')

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)

import hlib

SCALES = sys.argv[1:] or ['1.0', '1.25']


def side(nid, p, mat, u, v):
    return (
        f'\t\tside\n\t\t{{\n\t\t\t"id" "{nid()}"\n\t\t\t"plane" "{p}"\n\t\t\t"material" "{mat}"\n'
        f'\t\t\t"uaxis" "[{u} 0] 0.25"\n\t\t\t"vaxis" "[{v} 0] 0.25"\n\t\t\t"rotation" "0"\n'
        f'\t\t\t"lightmapscale" "16"\n\t\t\t"smoothing_groups" "0"\n\t\t}}\n'
    )


def box_solid(nid, x0, y0, z0, x1, y1, z1, mat='DEV/DEV_MEASUREGENERIC01B'):
    sid = nid()
    s = f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n'
    s += side(nid, f'({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})', mat, '1 0 0', '0 -1 0')
    s += side(nid, f'({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})', mat, '1 0 0', '0 -1 0')
    s += side(nid, f'({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})', mat, '0 1 0', '0 0 -1')
    s += side(nid, f'({x1} {y1} {z0}) ({x1} {y0} {z0}) ({x1} {y0} {z1})', mat, '0 1 0', '0 0 -1')
    s += side(nid, f'({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})', mat, '1 0 0', '0 0 -1')
    s += side(nid, f'({x1} {y0} {z0}) ({x0} {y0} {z0}) ({x0} {y0} {z1})', mat, '1 0 0', '0 0 -1')
    return sid, s + '\t}\n'


def build_map(path):
    """Builds a sealed sandbox map with floor z=0 and two func_detail blocks for gesture checks."""
    counter = [100]

    def nid():
        counter[0] += 1
        return counter[0]

    _, ground = box_solid(nid, -1024, -1024, -16, 1024, 1024, 0)
    base = 'versioninfo\n{\n\t"editorversion" "400"\n}\nworld\n{\n\t"id" "1"\n\t"classname" "worldspawn"\n' + ground + '}\n'
    b1_sid, b1_txt = box_solid(nid, -256, -256, 0, -128, -128, 64)
    b2_sid, b2_txt = box_solid(nid, 64, -256, 0, 192, -128, 64)
    extras = (
        f'entity\n{{\n\t"id" "{nid()}"\n\t"classname" "func_detail"\n{b1_txt}}}\n'
        f'entity\n{{\n\t"id" "{nid()}"\n\t"classname" "func_detail"\n{b2_txt}}}\n'
    )
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, 'w', encoding='utf-8', newline='\r\n') as f:
        f.write(base + extras)
    return b1_sid, b2_sid


def ctrl(ed, k, frames=8):
    ed.inp({'key_down': 'Control'}, {'key': k}, {'key_up': 'Control'}, frames=frames)


def drag(ed, a, b, frames=14):
    ed.inp(
        {'move': list(a)},
        {'wait': 2},
        {'press': 'left'},
        {'wait': 2},
        {'drag': {'to': list(b), 'frames': frames}},
        {'wait': 3},
        {'release': 'left'},
        frames=6,
    )


def shift_click(ed, p, frames=6):
    ed.inp(
        {'move': list(p)},
        {'wait': 2},
        {'key_down': 'Shift'},
        {'wait': 1},
        {'click': 'left'},
        {'wait': 1},
        {'key_up': 'Shift'},
        frames=frames,
    )


def px(ed, *pts):
    return ed.house(op='screen', pts=[list(p) for p in pts])['px']


def ent_pos(ed, eid):
    rows = ed.call(cmd='list', query=str(eid), limit=10)['entities']
    row = next((x for x in rows if x['id'] == eid), None)
    return row['origin'] if row else None


def _is_vec3(v):
    return (
        isinstance(v, (list, tuple))
        and len(v) == 3
        and all(isinstance(c, (int, float)) and not isinstance(c, bool) and math.isfinite(c) for c in v)
    )


def brush_bounds(info):
    bounds = info.get('bounds')
    if (
        info.get('selected', 0) < 1
        or not isinstance(bounds, (list, tuple))
        or len(bounds) != 2
        or not (_is_vec3(bounds[0]) and _is_vec3(bounds[1]))
        or not all(bounds[0][i] < bounds[1][i] for i in range(3))
    ):
        raise RuntimeError(f'brush info returned invalid bounds: {info!r}')
    return bounds[0], bounds[1]


def brush_box(ed, bid):
    ed.call(cmd='brush', op='select', ids=[bid], exact=True)
    ed.settle(3)
    return brush_bounds(ed.call(cmd='brush', op='info'))


def place_prop(ed, model, pos):
    if not model:
        raise RuntimeError(f'prop model path is required to place prop at {pos!r}')
    ok, res = ed.try_call(cmd='place', model=model, pos=pos, ground=False)
    if not ok or not isinstance(res, dict) or 'id' not in res:
        raise RuntimeError(f'failed to place prop {model!r} at {pos!r}: {res!r}')
    return res['id']


def run_scale(scale):
    tag = 'gestures_' + scale.replace('.', '')
    sb_root = f'{hlib.W}/{tag}'
    shutil.rmtree(sb_root, ignore_errors=True)
    os.makedirs(sb_root + '/maps', exist_ok=True)
    map_path = f'{sb_root}/maps/scene.vmf'
    clip_path = f'{sb_root}/clipboard.txt'
    b1_sid, b2_sid = build_map(map_path)

    extra_env = {
        'WF_SCALE': scale,
        'WF_EDIT_BASE': sb_root + '/base',
        'WF_AUTOSAVE_DIR': sb_root + '/autosave',
        'WF_EDIT_DIR': sb_root + '/edit',
        'WF_OUT_DIR': sb_root + '/out',
        'WF_OWNER_EDITS': sb_root + '/owner_edits.json',
        'WF_SETTINGS': sb_root + '/settings.json',
        'WF_PREFS': sb_root + '/prefs.json',
        'WF_MAPS_DIR': sb_root + '/maps',
        'WF_CLIPBOARD_TEXT_FILE': clip_path,
        'WF_CLIPBOARD_FILE': sb_root + '/no_picture.png',
        'WF_WINDOW': '1280x800',
    }

    def launch(label):
        e = hlib.Ed(f'{tag}_{label}', extra_env=extra_env, args=(map_path,))
        e.wait_loaded()
        e.settle(6)
        e.call(cmd='settings', set={'simple': False, 'surface_snap': False, 'stick': False})
        e.call(cmd='view', snap=True, grid=16.0)
        e.settle(6)
        return e

    ed = launch('main')
    try:
        ed.call(cmd='camera', pos=[-64, -760, 420], ang=[28, 90])
        # ensure «Всё» (ordinary Select mode)
        ed.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=6)
        ed.settle(8)

        # Place two elevated props:
        # prop_solo stands at (320, -192, 160) over open z=0 floor
        # prop_above stands at (-192, -192, 160) directly 96 units above block b1 (top z=64)
        model = 'models/props_junk/wood_crate001a.mdl'
        prop_solo = place_prop(ed, model, [320.0, -192.0, 160.0])
        prop_above = place_prop(ed, model, [-192.0, -192.0, 160.0])
        ed.call(cmd='select', clear=True)
        ed.settle(6)

        # ------------------------------------------------------------------ Priority 1: Faces & Escape
        ed.call(cmd='brush', op='select', ids=[b1_sid], exact=True)
        ed.settle(4)
        ed.key('g')  # enter Faces tool via shortcut
        ed.settle(5)
        hlib.check(ed.ui().get('tool') == 'Faces', f'{tag}: G opens Faces tool')

        # Select two actual faces on b1 by clicking its top and south faces
        top_pt, south_pt = px(ed, [-192, -192, 64], [-192, -256, 32])
        ed.click_at(top_pt[0], top_pt[1])
        shift_click(ed, south_pt)
        finfo = ed.call(cmd='face', op='info')
        ufaces = ed.ui().get('faces') or {}
        hlib.check(finfo.get('selected', 0) >= 2 and ufaces.get('polys', 0) >= 2,
                   f'{tag}: Faces selected >=2 actual faces with drawn polys ({finfo.get("selected")}, {ufaces})')
        ed.shot('faces_selected')

        # Modal Escape must NOT be stolen by face selection
        ed.click('top:settings')
        ed.settle(4)
        hlib.check(ed.ui().get('settings_open') is True, f'{tag}: Settings modal opened over Faces')
        ed.key('Escape')
        ed.settle(4)
        hlib.check(ed.ui().get('settings_open') is False, f'{tag}: first Escape closed Settings modal')
        hlib.check((ed.ui().get('faces') or {}).get('polys', 0) >= 2,
                   f'{tag}: modal Escape did not steal face selection')

        # Escape in Faces clears face selection and highlight polys while keeping object selected
        ed.key('Escape')
        ed.settle(4)
        finfo = ed.call(cmd='face', op='info')
        ufaces = ed.ui().get('faces') or {}
        hlib.check(finfo.get('selected') == 0 and finfo.get('drawn_polys') == 0 and ufaces.get('polys') == 0,
                   f'{tag}: Escape in Faces cleared selection and highlight ({finfo}, {ufaces})')
        hlib.check(b1_sid in (ed.call(cmd='status').get('brush_selection') or []),
                   f'{tag}: object stays selected after clearing faces')

        # Select faces again, leave Faces via keyboard shortcut (Q -> Select)
        ed.click_at(top_pt[0], top_pt[1])
        shift_click(ed, south_pt)
        hlib.check((ed.ui().get('faces') or {}).get('polys', 0) >= 2, f'{tag}: re-selected faces before Q switch')
        ed.key('q')
        ed.settle(5)
        ufaces = ed.ui().get('faces') or {}
        finfo = ed.call(cmd='face', op='info')
        hlib.check(ed.ui().get('tool') == 'Select', f'{tag}: Q left Faces to Select')
        hlib.check(ufaces.get('count') == 0 and ufaces.get('polys') == 0 and not ufaces.get('hover') and finfo.get('selected') == 0,
                   f'{tag}: leaving Faces via Q dismissed face selection/highlight ({ufaces}, {finfo})')
        hlib.check(b1_sid in (ed.call(cmd='status').get('brush_selection') or []),
                   f'{tag}: object stayed selected after leaving Faces via Q')
        ed.shot('faces_left')

        # Escape after leaving Faces clears object selection
        ed.key('Escape')
        ed.settle(4)
        st = ed.call(cmd='status')
        hlib.check(st.get('brush_selection_count') == 0 and st.get('selection_count') == 0,
                   f'{tag}: Escape after leaving Faces cleared object selection ({st.get("brush_selection_count")}, {st.get("selection_count")})')

        # Repeat leaving Faces via UI strip click
        ed.call(cmd='brush', op='select', ids=[b1_sid], exact=True)
        ed.key('g')
        ed.click_at(top_pt[0], top_pt[1])
        hlib.check((ed.ui().get('faces') or {}).get('polys', 0) >= 1, f'{tag}: face selected before strip click')
        ed.click('tool:Выбор')
        ed.settle(5)
        ufaces = ed.ui().get('faces') or {}
        hlib.check(ed.ui().get('tool') == 'Select' and ufaces.get('count') == 0 and ufaces.get('polys') == 0,
                   f'{tag}: leaving Faces via strip tile cleared face highlight ({ufaces})')
        ed.key('Escape')
        ed.settle(4)

        # ------------------------------------------------------------------ Priority 2: Movement height preservation
        # Elevated single prop horizontal drag across z=0 floor keeps world Z=160 and grid snap
        ed.call(cmd='camera', pos=[320, -580, 340], ang=[24, 90])
        ed.call(cmd='select', ids=[prop_solo], clear=True, exact=True)
        ed.settle(5)
        p0 = ent_pos(ed, prop_solo)
        hlib.check(p0 is not None and abs(p0[2] - 160.0) < 0.05, f'{tag}: elevated solo prop starts at z=160 ({p0})')
        hd = (ed.ui().get('handles') or {})
        xy_pt = (hd.get('planes') or [None])[0] or hd.get('centre') or px(ed, p0)[0]
        dst_px = px(ed, [p0[0] + 96.0, p0[1] + 64.0, p0[2]])[0]
        ed.inp({'move': list(xy_pt)}, frames=3)
        ed.shot('solo_before_drag')
        drag(ed, xy_pt, dst_px)
        p1 = ent_pos(ed, prop_solo)
        hlib.check(abs(p1[2] - p0[2]) < 0.05, f'{tag}: horizontal drag kept elevated prop world Z ({p0} -> {p1})')
        hlib.check(abs(p1[0] - p0[0]) >= 16.0 or abs(p1[1] - p0[1]) >= 16.0, f'{tag}: elevated prop moved horizontally ({p0} -> {p1})')
        hlib.check(abs(p1[0] % 16.0) < 0.05 and abs(p1[1] % 16.0) < 0.05, f'{tag}: grid snap preserved ({p1})')

        # Repeated drag keeps world Z=160
        hd = (ed.ui().get('handles') or {})
        xy_pt2 = (hd.get('planes') or [None])[0] or hd.get('centre') or px(ed, p1)[0]
        dst_px2 = px(ed, [p1[0] - 64.0, p1[1] + 48.0, p1[2]])[0]
        drag(ed, xy_pt2, dst_px2)
        p2 = ent_pos(ed, prop_solo)
        hlib.check(abs(p2[2] - p0[2]) < 0.05, f'{tag}: repeated horizontal drag kept world Z ({p1} -> {p2})')

        # Undo restores p1 then p0
        ctrl(ed, 'z')
        p_undo1 = ent_pos(ed, prop_solo)
        hlib.check(all(abs(p_undo1[i] - p1[i]) < 0.05 for i in range(3)), f'{tag}: undo restored first drag ({p_undo1} vs {p1})')
        ctrl(ed, 'z')
        p_undo0 = ent_pos(ed, prop_solo)
        hlib.check(all(abs(p_undo0[i] - p0[i]) < 0.05 for i in range(3)), f'{tag}: second undo restored origin ({p_undo0} vs {p0})')

        # Explicit vertical move (PageUp = +grid Z) applies indicated vertical delta
        ed.key('PageUp')
        p_up = ent_pos(ed, prop_solo)
        hlib.check(abs((p_up[2] - p0[2]) - 16.0) < 0.05, f'{tag}: explicit vertical move raised Z by +16 ({p0[2]} -> {p_up[2]})')
        ctrl(ed, 'z')
        ed.key('Escape')
        ed.settle(4)

        # ------------------------------------------------------------------ Priority 3: Mixed block + elevated prop
        ed.call(cmd='camera', pos=[-64, -760, 420], ang=[28, 90])
        ed.settle(5)
        # 3a. Additive Shift+click selection in ordinary Select
        center = [640.0 / float(scale), 400.0 / float(scale)]

        def aim_b1():
            ed.call(cmd='camera', pos=[-192, -430, 32], ang=[0, 90])
            ed.inp({'move': center}, frames=4)

        def aim_prop():
            ed.call(cmd='camera', pos=[-192, -430, 160], ang=[0, 90])
            ed.inp({'move': center}, frames=4)
            hlib.check(prop_above in (ed.ui().get('hover_ids') or []), f'{tag}: elevated crate is under cursor')

        aim_b1()
        ed.click_at(center[0], center[1])
        aim_prop()
        shift_click(ed, center)
        st = ed.call(cmd='status')
        hlib.check(b1_sid in (st.get('brush_selection') or []) and prop_above in (st.get('selection') or []),
                   f'{tag}: Shift+click selected block and elevated prop together (brushes={st.get("brush_selection")}, ents={st.get("selection")})')

        # 3b. Rectangle selection (frame) around block b1 + elevated prop_above
        ed.key('Escape')
        ed.settle(4)
        ed.call(cmd='camera', pos=[-64, -760, 420], ang=[28, 90])
        ed.settle(5)
        corners = px(ed, [-272, -272, 0], [-112, -112, 192], [-272, -112, 192], [-112, -272, 0])
        xs = [c[0] for c in corners]
        ys = [c[1] for c in corners]
        # Left-to-right frame enclosing both
        drag(ed, [min(xs) - 24, min(ys) - 24], [max(xs) + 24, max(ys) + 24], frames=14)
        st = ed.call(cmd='status')
        hlib.check(b1_sid in (st.get('brush_selection') or []) and prop_above in (st.get('selection') or []),
                   f'{tag}: rectangle frame selected block and elevated prop together (brushes={st.get("brush_selection")}, ents={st.get("selection")})')

        # 3c. Ctrl+G groups block + elevated prop; clicking either re-selects both
        ctrl(ed, 'g')
        st = ed.call(cmd='status')
        hlib.check(st.get('groups', 0) >= 1, f'{tag}: Ctrl+G created mixed group (groups={st.get("groups")})')
        ed.key('Escape')
        ed.settle(4)
        aim_b1()
        ed.click_at(center[0], center[1])
        st = ed.call(cmd='status')
        hlib.check(b1_sid in (st.get('brush_selection') or []) and prop_above in (st.get('selection') or []),
                   f'{tag}: clicking grouped block re-selected both block and elevated prop')
        ed.shot('mixed_selected')

        # 3d. Rigid horizontal drag of mixed group preserves exact Z and relative height offset
        lo_before, hi_before = brush_box(ed, b1_sid)
        # Re-select mixed group (brush_box used exact=True)
        ed.call(cmd='select', clear=True)
        aim_b1()
        ed.click_at(center[0], center[1])
        prop_before = ent_pos(ed, prop_above)
        rel_before = [prop_before[i] - lo_before[i] for i in range(3)]
        aim_prop()
        drag(ed, center, [center[0] + 110.0 / float(scale), center[1] + 42.0 / float(scale)])
        prop_after = ent_pos(ed, prop_above)
        b_info = ed.call(cmd='brush', op='info')
        lo_after, hi_after = brush_bounds(b_info)
        rel_after = [prop_after[i] - lo_after[i] for i in range(3)]
        hlib.check(abs(lo_before[0] - lo_after[0]) > 15.0, f'{tag}: mixed assembly actually moved')
        hlib.check(abs(lo_after[2] - lo_before[2]) < 0.05 and abs(prop_after[2] - prop_before[2]) < 0.05,
                   f'{tag}: mixed horizontal drag preserved both Z heights (block {lo_before[2]}->{lo_after[2]}, prop {prop_before[2]}->{prop_after[2]})')
        hlib.check(all(abs(rel_after[i] - rel_before[i]) < 0.05 for i in range(3)),
                   f'{tag}: mixed horizontal drag preserved exact relative offset ({rel_before} -> {rel_after})')
        ed.shot('mixed_moved')

        # One Ctrl+Z undoes the entire mixed move together
        ctrl(ed, 'z')
        prop_u = ent_pos(ed, prop_above)
        b_u = brush_bounds(ed.call(cmd='brush', op='info'))[0]
        hlib.check(all(abs(prop_u[i] - prop_before[i]) < 0.05 for i in range(3))
                   and all(abs(b_u[i] - lo_before[i]) < 0.05 for i in range(3)),
                   f'{tag}: one Undo restored both block and elevated prop ({b_u}, {prop_u})')

        # 3e. Ctrl+C / Ctrl+V copies mixed block + elevated prop with group and relative height
        ctrl(ed, 'c')
        ed.call(cmd='camera', pos=[-420, -500, 400], ang=[55, 90])
        paste_px = center
        ed.inp({'move': list(paste_px)}, {'wait': 3}, frames=3)
        ctrl(ed, 'v', frames=12)
        st = ed.call(cmd='status')
        pasted_brushes = st.get('brush_selection') or []
        pasted_ents = st.get('selection') or []
        hlib.check(len(pasted_brushes) == 1 and len(pasted_ents) == 1
                   and pasted_brushes[0] != b1_sid and pasted_ents[0] != prop_above,
                   f'{tag}: Ctrl+C/V pasted and selected new block and new elevated prop ({pasted_brushes}, {pasted_ents})')
        if pasted_brushes and pasted_ents:
            pb_lo = brush_bounds(ed.call(cmd='brush', op='info'))[0]
            pe_pos = ent_pos(ed, pasted_ents[0])
            pasted_rel = [pe_pos[i] - pb_lo[i] for i in range(3)]
            hlib.check(all(abs(pasted_rel[i] - rel_before[i]) < 1.0 for i in range(3)),
                       f'{tag}: pasted block+prop kept relative offset ({pasted_rel} vs {rel_before})')
            hlib.check(st.get('groups', 0) >= 2, f'{tag}: pasted block+prop kept its mixed group (groups={st.get("groups")})')

        # 3f. Save and reopen verifies mixed groups and coordinates survive
        ctrl(ed, 's', frames=15)
        time.sleep(1.0)
        ed.stop()

        ed = launch('reopen')
        ed.call(cmd='camera', pos=[-64, -760, 420], ang=[28, 90])
        # ensure «Всё» (ordinary Select mode)
        ed.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=6)
        ed.settle(8)
        st = ed.call(cmd='status')
        hlib.check(st.get('groups', 0) >= 2, f'{tag}: mixed groups survived save/reopen (groups={st.get("groups")})')
        aim_b1()
        ed.click_at(center[0], center[1])
        st = ed.call(cmd='status')
        hlib.check(b1_sid in (st.get('brush_selection') or []) and prop_above in (st.get('selection') or []),
                   f'{tag}: after save/reopen clicking grouped block still selects both block and elevated prop')
    finally:
        ed.stop()


hlib.install_copy()
for s in SCALES:
    run_scale(s)

print('FAILS:', len(hlib.FAILS))
for msg in hlib.FAILS:
    print('  -', msg)
sys.exit(1 if hlib.FAILS else 0)
