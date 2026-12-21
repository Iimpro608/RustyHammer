"""«Онлайн» with the assistant: a server on 127.0.0.1, editors A and B on one map, an assistant on A through the
real bridge. A batch of two lamps, a block stretched up and its faces given another material reaches B whole; undo_batch takes it
back in A and in B, and both hold the same map after each.

    WF_SANDBOX=<scratch> WF_COLLAB_EXE=<built exe> WF_MCP_EXE=<wfedit-mcp.exe> python -I scripts/checks/assist_collab.py
"""
import json, os, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, box, check, until  # noqa: E402

MCP = os.environ.get('WF_MCP_EXE', '')
INIT = {'protocolVersion': '2025-06-18', 'capabilities': {}, 'clientInfo': {'name': 'check', 'version': '1'}}
AREA = {'min': [-512.0, -512.0, -64.0], 'max': [512.0, 512.0, 512.0]}


class Bridge:
    def __init__(self, env):
        self.p = subprocess.Popen([MCP], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, creationflags=0x4000)
        self.n = 0
        self.rpc('initialize', INIT)

    def rpc(self, method, params):
        self.n += 1
        self.p.stdin.write((json.dumps({'jsonrpc': '2.0', 'id': self.n, 'method': method, 'params': params}, ensure_ascii=False) + '\n').encode())
        self.p.stdin.flush()
        while True:
            line = self.p.stdout.readline()
            if not line:
                raise RuntimeError(f'bridge closed (exit {self.p.poll()})')
            r = json.loads(line)
            if r.get('id') == self.n:
                return r

    def tool(self, name, **args):
        r = self.rpc('tools/call', {'name': name, 'arguments': args})['result']
        text = next((c['text'] for c in r['content'] if c['type'] == 'text'), '')
        try:
            return r['isError'], json.loads(text)
        except ValueError:
            return r['isError'], text

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(10)
        except Exception:
            self.p.kill()


def lights(ed):
    r = ed.call(cmd='list', **{'class': 'light'})
    return len(r.get('entities', r.get('items', [])))


def blocks(ed):
    return ed.call(cmd='get_region', kinds=['block'], **AREA)['total']


if not os.path.isfile(MCP):
    sys.exit(f'FAIL WF_MCP_EXE does not name the bridge: {MCP!r}')
L.init('assist_collab', 'together', editors=2)
FLOOR = 'CONCRETE/CONCRETEFLOOR001A'
L.write_map([box(-1024, -1024, -16, 1024, 1024, 0, FLOOR, 2)],
            'entity\n{\n\t"id" "1100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "-600 -600 8"\n}\n')

srv = A = B = br = None
try:
    srv = L.Server()
    A = Ed('a')
    A.join('Аня', srv.port)
    B = Ed('b')
    B.join('Боря', srv.port)
    A.call(cmd='settings', set={'assist': True})
    ptr = L.W + '/a/data/assist.json'
    check(until('assist.json', lambda: os.path.isfile(ptr), 15) is not None, 'A: access for the assistant is on')
    br = Bridge({**L.env('a'), 'WF_ASSIST_EDITOR_IMAGE': 'wfcollab.exe'})
    err, st = br.tool('status')
    check(not err and st.get('loaded'), 'the assistant reaches A through the bridge')
    l0, b0 = lights(B), blocks(B)
    undo0 = A.call(cmd='status')['undo']

    err, body = br.tool('batch_begin', label='две лампы и стенка')
    check(not err and body.get('online'), f'batch_begin knows the map is shared: {body}')
    for i in range(2):
        err, body = br.tool('place', **{'class': 'light', 'pos': [128.0 * i, 0.0, 96.0], 'ground': False})
        check(not err, f'place lamp {i}: {str(body)[:70]}')
    err, blk = br.tool('make_block', min=[-64.0, 200.0, 0.0], max=[64.0, 216.0, 96.0], **{'class': 'world'})
    check(not err and isinstance(blk, dict), f'make_block: {str(blk)[:70]}')
    bid = blk['created'] if isinstance(blk, dict) else None
    if bid:
        top = next(f['side'] for f in blk['faces'] if f['normal'][2] > 0.9)
        err, mesh = br.tool('edit_mesh', brush=bid, faces=[{'side': top, 'dist': 32.0}])
        check(not err, f'edit_mesh: {str(mesh)[:70]}')
        bid = mesh.get('brush', bid) if isinstance(mesh, dict) else bid
        err, paint = br.tool('paint_faces', brushes=[bid], material=L.WALL)
        check(not err, f'paint_faces: {str(paint)[:70]}')
    err, body = br.tool('ground_edit', op='create', faces=[[2, 0]])
    check(err and 'Онлайн' in str(body), f'new ground is refused in a shared map: {str(body)[:70]}')
    check(not br.tool('batch_end')[0], 'batch_end')
    check(A.call(cmd='status')['undo'] == undo0 + 1, 'in A it is one undo step')

    check(L.same(A, B, timeout=20) is not None, 'A and B hold the same map after the batch')
    check(lights(B) == l0 + 2 and blocks(B) == b0 + 1, f'B has both lamps and the block ({lights(B)} lamps, {blocks(B)} blocks)')
    if bid:
        item = (B.call(cmd='get_region', ids=[bid], level='geometry').get('items') or [{}])[0]
        mats = {s.get('material', '').upper() for s in item.get('sides', item.get('faces', []))}
        check(abs((item.get('max') or [0, 0, 0])[2] - 128.0) < 0.01, f'B has the block with its top moved up to 128 ({item.get("max")})')
        check(mats == {L.WALL.upper()}, f'B has every face of the block in the wall material ({mats})')
    A.shot('1_batch')
    B.shot('1_batch')

    err, body = br.tool('undo_batch')
    check(not err, f'undo_batch: {str(body)[:70]}')
    check(A.call(cmd='status')['undo'] == undo0, 'A: the step is gone')
    check(L.same(A, B, timeout=20) is not None, 'A and B hold the same map after undo_batch')
    check(lights(B) == l0 and blocks(B) == b0, f'B: the lamps and the block are gone ({lights(B)} lamps, {blocks(B)} blocks)')
    B.shot('2_undone')

    # B renames a lamp of the assistant's in the middle of its batch: the batch goes on as a new step,
    # and undo_batch takes only the assistant's later part back, not B's name
    def name(ed, i):
        return next(iter(ed.call(cmd='list', expr=f'id={i}', limit=1).get('entities', [])), {}).get('targetname')
    u1 = A.call(cmd='status')['undo']
    check(not br.tool('batch_begin', label='лампа')[0], 'batch_begin again')
    err, lamp = br.tool('place', **{'class': 'light', 'pos': [0.0, -128.0, 96.0], 'ground': False})
    lid = lamp.get('id') if isinstance(lamp, dict) else None
    check(not err and lid, f'the assistant placed a lamp ({str(lamp)[:60]})')
    check(not br.tool('set', ids=[lid], kv={'targetname': 'lamp_a'})[0], 'and named it')
    check(until('B sees the lamp', lambda: name(B, lid) == 'lamp_a', 20) is not None, 'B sees the named lamp')
    # what A has selected is held for A in a shared map
    A.call(cmd='select', ids=[])
    check(until('A lets the lamp go', lambda: B.try_call(cmd='set', ids=[lid], kv={'targetname': 'lamp_b'})[0] and name(B, lid) == 'lamp_b', 20) is not None, 'B renames it')
    check(until('A sees B\'s name', lambda: name(A, lid) == 'lamp_b', 20) is not None, 'A sees the name B gave it')
    err, body = br.tool('set', ids=[lid], kv={'_light': '255 128 64 300'})
    check(not err, f'the assistant changes the lamp again: {str(body)[:60]}')
    check(not br.tool('batch_end')[0], 'batch_end')
    check(A.call(cmd='status')['undo'] == u1 + 2, f'B\'s change splits the batch into two steps ({A.call(cmd="status")["undo"] - u1})')
    err, body = br.tool('undo_batch')
    check(not err, f'undo_batch: {str(body)[:70]}')
    check(L.same(A, B, timeout=20) is not None, 'A and B hold the same map')
    check(name(A, lid) == 'lamp_b' and name(B, lid) == 'lamp_b', f'B\'s name stays ({name(A, lid)}, {name(B, lid)})')
finally:
    if br:
        br.close()
    for e in (A, B):
        if e:
            e.kill()
    if srv:
        srv.kill()
L.finish('assist_collab')
