"""UI regression check for right-pane 'Ещё -> Все ключи' and 'Ключи выбранных':
checks narrow side panel & scales 1.0 / 1.25 with long model, rh_mat1, rh_mat2 values,
verifies value field majority width, reachable copy/remove buttons, read-only classname,
textaudit cleanliness, and Enter/undo editing semantics."""
import os, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mechlib
import nmlib
from nmlib import check, finish

LONG_MODEL = 'models/props_c17/oildrum001.mdl'
LONG_MAT1 = 'wood_plank_old>custom/materials/architecture/wood/oak_planks_weathered_long_variant_01'
LONG_MAT2 = 'metal_hinge_01>custom/materials/architecture/metal/iron_forged_dark_patina_variant_02'


def rect_w(r):
    return r[2] - r[0]


def rect_w_pt(r, zoom):
    return rect_w(r) / zoom


def stable_ui(ed, mark='card:view'):
    ed.wait_rect(mark)
    ed.wait_rect('card:view')
    ed.settle(4)
    return ed.ui()


def check_side_width(before, after, label, tol=5.0):
    check(before is not None and after is not None, f'{label}: side present before/after')
    if before and after:
        wb, wa = rect_w(before), rect_w(after)
        check(abs(wa - wb) <= tol, f'{label}: side width stable ({wb:.1f}px -> {wa:.1f}px, tol {tol:.0f}px)')


def check_row(rects, view, prefix, key, zoom, has_del=True):
    rk = rects.get(f'{prefix}:key:{key}')
    rv = rects.get(f'{prefix}:val:{key}')
    rc = rects.get(f'{prefix}:copy:{key}')
    rd = rects.get(f'{prefix}:del:{key}')
    check(rk is not None and rv is not None and rc is not None, f'{prefix}:{key} marks present')
    if not (rk and rv and rc):
        return
    kw = rect_w_pt(rk, zoom)
    vw = rect_w_pt(rv, zoom)
    check(vw > kw and vw >= 80.0, f'{prefix}:{key} value width {vw:.1f}pt > key {kw:.1f}pt (>=80pt)')
    check(rc[0] >= rv[2] - 2.0, f'{prefix}:{key} copy button after value ({rc[0]:.1f} >= {rv[2]:.1f})')
    if view:
        check(rc[2] <= view[2] + 2.0, f'{prefix}:{key} copy inside card:view ({rc[2]:.1f} <= {view[2]:.1f})')
    if has_del:
        check(rd is not None, f'{prefix}:{key} delete mark present')
        if rd:
            check(rd[0] >= rc[2] - 2.0, f'{prefix}:{key} delete after copy ({rd[0]:.1f} >= {rc[2]:.1f})')
            if view:
                check(rd[2] <= view[2] + 2.0, f'{prefix}:{key} delete inside card:view ({rd[2]:.1f} <= {view[2]:.1f})')
    else:
        check(rd is None, f'{prefix}:{key} has no delete button')


def run_scale(scale):
    tag = f'cardkeys_{int(scale * 100)}'
    os.environ['WF_WINDOW'] = '1120x780'
    clip_dir = os.path.join(nmlib.SB, tag)
    os.makedirs(clip_dir, exist_ok=True)
    clip_path = os.path.join(clip_dir, 'clipboard.txt')
    if os.path.exists(clip_path):
        os.remove(clip_path)
    os.environ['WF_CLIPBOARD_TEXT_FILE'] = clip_path

    r = mechlib.Run(tag, scale=scale)
    try:
        r.new_map(f'Ключи {int(scale * 100)}')
        ed = r.ed
        ed.click('seg:Полный', frames=8)
        z = r.ground_z(0, 0) + 8
        ent1 = ed.call(
            cmd='place',
            model=LONG_MODEL,
            pos=[0, 0, z],
            ground=False,
            kv={'rh_mat1': LONG_MAT1, 'rh_mat2': LONG_MAT2, 'targetname': 'door_test_prop'},
        )['id']
        ed.call(cmd='select', ids=[ent1], clear=True)
        ed.call(cmd='ui', panel='props')
        ed.settle(8)

        side_before = (stable_ui(ed, 'card:view').get('rects') or {}).get('side')
        r.cclick('card:Ещё')
        ed.settle(6)
        r.cclick('card:more:all_keys')
        ed.settle(8)

        ui = stable_ui(ed, 'card:kv:val:rh_mat2')
        rects = ui.get('rects') or {}
        view = rects.get('card:view')
        side = rects.get('side')
        zoom = ui.get('zoom') or scale
        check_side_width(side_before, side, f'scale {scale}: all_keys')

        check_row(rects, view, 'card:kv', 'classname', zoom, has_del=False)
        check_row(rects, view, 'card:kv', 'model', zoom, has_del=True)
        check_row(rects, view, 'card:kv', 'rh_mat1', zoom, has_del=True)
        check_row(rects, view, 'card:kv', 'rh_mat2', zoom, has_del=True)

        texts = ui.get('texts') or {}
        check(not texts.get('cut') and not texts.get('overlap') and not texts.get('offscreen'),
              f'scale {scale}: textaudit clean ({texts})')

        if rects.get('card:kv:val:rh_mat2'):
            ed.scroll_to(rects['card:kv:val:rh_mat2'], 'card:kv:val:rh_mat2', area='card:view')
        print('shot:', ed.shot('all_keys'), flush=True)

        # Click copy on rh_mat1 (must write full value to sandbox clipboard file, no owner clipboard touch)
        r.cclick('card:kv:copy:rh_mat1')
        ed.settle(4)
        copied = r.wait(
            lambda: open(clip_path, encoding='utf-8').read() if os.path.exists(clip_path) else '',
            limit=5,
            step=0.1,
        ) or ''
        check(copied == LONG_MAT1, f'scale {scale}: copy wrote full rh_mat1 ({len(copied)}/{len(LONG_MAT1)} chars)')

        # Edit targetname via Enter and undo
        r.cclick('card:kv:val:targetname')
        ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'text': 'door_renamed'}, {'key': 'Enter'}, frames=8)
        kv_after = r.head(ent1)
        check(kv_after.get('targetname') == 'door_renamed', f'scale {scale}: Enter writes value ({kv_after.get("targetname")})')
        ed.call(cmd='undo')
        ed.settle(4)
        kv_undo = r.head(ent1)
        check(kv_undo.get('targetname') == 'door_test_prop', f'scale {scale}: undo restores value ({kv_undo.get("targetname")})')

        # Multi-selection keys check
        ent2 = ed.call(
            cmd='place',
            model=LONG_MODEL,
            pos=[96, 0, z],
            ground=False,
            kv={'rh_mat1': LONG_MAT1, 'rh_mat2': 'metal_hinge_01>other/material/path'},
        )['id']
        ed.call(cmd='select', ids=[ent1, ent2], clear=True)
        ed.call(cmd='ui', panel='props')
        ed.settle(8)

        side_m_before = (stable_ui(ed, 'card:multi:keys').get('rects') or {}).get('side')
        r.cclick('card:multi:keys')
        ed.settle(8)
        ui2 = stable_ui(ed, 'card:multi_kv:val:rh_mat2')
        rects2 = ui2.get('rects') or {}
        view2 = rects2.get('card:view')
        side2 = rects2.get('side')
        zoom2 = ui2.get('zoom') or scale
        check_side_width(side_m_before, side2, f'scale {scale}: multi_keys')

        check_row(rects2, view2, 'card:multi_kv', 'classname', zoom2, has_del=False)
        check_row(rects2, view2, 'card:multi_kv', 'rh_mat1', zoom2, has_del=True)
        check_row(rects2, view2, 'card:multi_kv', 'rh_mat2', zoom2, has_del=True)
        if rects2.get('card:multi_kv:val:rh_mat2'):
            ed.scroll_to(rects2['card:multi_kv:val:rh_mat2'], 'card:multi_kv:val:rh_mat2', area='card:view')
        print('shot:', ed.shot('multi_keys'), flush=True)
    finally:
        r.ed.stop()


if __name__ == '__main__':
    for sc in (1.0, 1.25):
        run_scale(sc)
    finish()
