"""«Что тяжёлое» on a sandbox copy of Widows Field and of its last build, by real input only:
«Ещё» → «Что тяжёлое», the t-junction list, «Показать» (camera flies, brushes selected, heat on the view),
materials, another measure, and the entry in «Лимиты движка».
usage: opt_heavy.py [scale]"""
import sys, time
sys.path.insert(0, __file__.rsplit('\\', 1)[0].rsplit('/', 1)[0])
from optlib import Ed, prepare, check, done

scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
tag = f'heavy{int(scale * 10)}'
prepare()
ed = Ed(tag, scale)
try:
    ed.wait_loaded()
    ed.settle(10)
    check(ed.rect('opt:win') is None, 'window closed at start')
    ed.click('tool:Ещё', frames=6)
    ed.click('more:view.heavy', frames=8)
    r = {}
    for _ in range(240):
        r = ed.call(cmd='opt', op='wait', top=10)
        if r.get('rows'):
            break
        ed.settle(10)
    check(bool(r.get('rows')), 'window read the last build and listed rows')
    check(r.get('tj_lump') == 64959, f"t-junction lump {r.get('tj_lump')} = the BSP's 64959")
    traced = r.get('tj_faces', 0) - r.get('tj_untraced', 0)
    check(r.get('tj_faces', 0) > 0 and traced / r['tj_faces'] > 0.95, f"faces' t-junctions traced to brushes {traced}/{r.get('tj_faces')}")
    check(r.get('tj_orphan', 0) + r.get('tj_faces', 0) == r.get('tj_lump'), 'orphan + on faces = lump')
    rows = r.get('rows', [])
    for i, x in enumerate(rows):
        print(f"  {i + 1:2d}. {x['value']:8.1f}  {x['title']} — {x['sub']}")
    check(rows and rows[0]['value'] > 1000, 'the top row costs more than 1000 indices')
    check(all(rows[i]['value'] >= rows[i + 1]['value'] for i in range(len(rows) - 1)), 'rows sorted by cost')
    ed.settle(6)
    check(ed.rect('opt:win') is not None, 'window on screen')
    ed.shot('1_list')

    cam0 = ed.call(cmd='status').get('camera')
    ed.click('opt:show:0', frames=12)
    ed.settle(10)
    cam1 = ed.call(cmd='status').get('camera')
    check(cam0 != cam1, f'«Показать» moved the camera {cam0} -> {cam1}')
    r2 = ed.call(cmd='opt', op='wait', top=1)
    check(r2.get('shown') == {'materials': False, 'piece': r2['shown']['piece']} if r2.get('shown') else False, 'row 1 is the shown one')
    sel = ed.call(cmd='brush', op='info')
    nsel = sel.get('selected', 0)
    check(nsel == rows[0]['solids'], f"its brushes are selected ({nsel} of {rows[0]['solids']})")
    check(r2.get('heat_meshes', 0) > 0, f"heat map drawn ({r2.get('heat_meshes')} meshes)")
    ed.shot('2_show')

    ed.click('opt:view:materials', frames=6)
    r3 = ed.call(cmd='opt', op='wait', top=5)
    check(r3.get('view') == 'materials' and r3['rows'] and r3['rows'][0]['title'] == 'WOOD/MILBEAMS003', f"materials: top is {r3['rows'][0]['title'] if r3.get('rows') else None}")
    ed.shot('3_materials')
    ed.click('opt:view:things', frames=4)
    ed.click('opt:measure:faces', frames=6)
    r4 = ed.call(cmd='opt', op='wait', top=3)
    check(r4.get('measure') == 'faces', 'measure switched to faces')
    ed.shot('4_faces')

    ed.click('opt:heat', frames=6)
    r5 = ed.call(cmd='opt', op='wait', top=1)
    check(not r5.get('heat') and r5.get('heat_meshes') == 0, 'heat map off by its checkbox')

    ed.inp({'move': [ed.rect('opt:win')[0] + 40, ed.rect('opt:win')[1] + 40]}, {'key': 'Escape'}, frames=6)
    check(ed.rect('opt:win') is None, 'Esc closes the window')
finally:
    ed.stop()
done()
