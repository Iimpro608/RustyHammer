"""The assistant link end to end, through the real bridge: access turned on in the settings, wfedit-mcp.exe found
by assist.json, initialize -> tools/list -> tools/call; a batch of three lights is one undo step and goes back in
one; the key, the forbidden commands and the file rules hold; a shot of the window with the plate. Scene commands
(blocks, corners, face looks, ground) in one batch and back with undo_batch; pictures of render_view and pick;
the bridge kept in the assistant folder and swapped for a newer build while the old one runs.

    WF_FIX_EXE=<rusty-hammer.exe> WF_MCP_EXE=<wfedit-mcp.exe> WF_FIX_SB=<sandbox> python assist_link.py
"""
import base64, json, os, shutil, socket, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fixlib
from fixlib import check, until

MCP = os.environ.get('WF_MCP_EXE', '')


class Bridge:
    def __init__(self, env):
        self.p = subprocess.Popen([MCP], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=0x4000)
        self.n = 0

    def rpc(self, method, params=None, notify=False):
        msg = {'jsonrpc': '2.0', 'method': method, 'params': params or {}}
        if not notify:
            self.n += 1
            msg['id'] = self.n
        self.p.stdin.write((json.dumps(msg, ensure_ascii=False) + '\n').encode())
        self.p.stdin.flush()
        if notify:
            return None
        while True:
            line = self.p.stdout.readline()
            if not line:
                raise RuntimeError(f'bridge closed (exit {self.p.poll()}): {self.p.stderr.read()[:500]!r}')
            r = json.loads(line)
            if r.get('id') == self.n:
                return r
            print('  note from the bridge:', r.get('method'))

    def tool(self, name, /, **args):
        r = self.rpc('tools/call', {'name': name, 'arguments': args})['result']
        text = next((c['text'] for c in r['content'] if c['type'] == 'text'), '')
        try:
            body = json.loads(text)
        except ValueError:
            body = text
        return r['isError'], body, r['content']

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(10)
        except Exception:
            self.p.kill()


def top_side(faces):
    return next(f['side'] for f in faces if f['normal'][2] > 0.9)


AREA = {'min': [-64.0, -64.0, -64.0], 'max': [320.0, 320.0, 256.0]}


def scene(br, ed):
    """Scene commands in a batch: a world slab made ground and raised, a block on it stretched up and its face
    restyled; one undo step, and undo_batch takes all of it back."""
    err, reg, _ = br.tool('get_region', **AREA)
    check(not err and isinstance(reg, dict) and 'items' in reg, f'get_region answers ({str(reg)[:80]})')
    before = reg.get('total', 0) if isinstance(reg, dict) else -1
    undo0 = ed.status()['undo']

    check(not br.tool('batch_begin', label='площадка')[0], 'batch_begin for the scene work')
    err, slab, _ = br.tool('make_block', min=[0.0, 0.0, 0.0], max=[256.0, 256.0, 16.0], **{'class': 'world'})
    check(not err and isinstance(slab, dict), f'make_block: a world slab ({str(slab)[:80]})')
    err, box, _ = br.tool('make_block', min=[32.0, 32.0, 16.0], max=[96.0, 96.0, 80.0])
    check(not err and isinstance(box, dict), f'make_block: a block on it ({str(box)[:80]})')
    if not (isinstance(slab, dict) and isinstance(box, dict)):
        return
    err, mesh, _ = br.tool('edit_mesh', brush=box['created'], faces=[{'side': top_side(box['faces']), 'dist': 32.0}])
    check(not err and isinstance(mesh, dict) and abs(mesh['max'][2] - 112.0) < 0.01, f'edit_mesh: the top went up 32 ({str(mesh)[:80]})')
    bid = mesh['brush'] if isinstance(mesh, dict) else box['created']
    err, paint, _ = br.tool('paint_faces', faces=[[bid, 0]], scale=[0.5, 0.5])
    check(not err and isinstance(paint, dict) and paint.get('changed_brushes') == 1, f'paint_faces: one face restyled ({str(paint)[:80]})')
    err, made, _ = br.tool('ground_edit', op='create', faces=[[slab['created'], top_side(slab['faces'])]], power=3)
    check(not err, f'ground_edit create: the slab top is ground ({str(made)[:80]})')
    err, raised, _ = br.tool('ground_edit', op='brush', center=[200.0, 200.0], radius=64.0, mode='raise', strength=24.0)
    check(not err and isinstance(raised, dict) and raised.get('changed_faces', 0) >= 1, f'ground_edit brush: raised ({str(raised)[:80]})')
    check(not br.tool('batch_end')[0], 'batch_end')
    st = ed.status()
    check(st['undo'] == undo0 + 1, f'blocks, corners, face look and ground are one undo step ({undo0} -> {st["undo"]})')
    check('Помощник: площадка' in json.dumps(ed.call(cmd='history'), ensure_ascii=False), 'named as the assistant\'s')

    err, col, _ = br.tool('check_collisions', **AREA)
    check(not err and isinstance(col, dict) and 'items' in col, f'check_collisions answers: {col.get("found") if isinstance(col, dict) else col}')
    err, val, _ = br.tool('validate_map')
    check(not err and isinstance(val, dict) and 'items' in val, f'validate_map answers: {val.get("by_kind") if isinstance(val, dict) else str(val)[:80]}')
    err, reg, _ = br.tool('get_region', **AREA, kinds=['block', 'ground'])
    check(not err and reg.get('total', 0) >= 2, f'get_region sees the new blocks ({reg.get("total") if isinstance(reg, dict) else reg})')

    vision(br, bid)

    err, body, _ = br.tool('undo_batch')
    check(not err, f'undo_batch: {str(body)[:80]}')
    check(ed.status()['undo'] == undo0, 'one undo took all of it back')
    err, reg, _ = br.tool('get_region', **AREA)
    check(not err and reg.get('total', -1) == before, f'nothing of it is left ({reg.get("total") if isinstance(reg, dict) else reg} of {before})')


def keep_images(content, stem):
    os.makedirs(fixlib.SHOTS, exist_ok=True)
    caption = ''
    n = 0
    for c in content:
        if c['type'] == 'text' and c['text'].startswith('render_view pass'):
            caption = c['text'].split('`')[1]
        elif c['type'] == 'image':
            open(f'{fixlib.SHOTS}/{stem}_{caption or n}.png', 'wb').write(base64.b64decode(c['data']))
            n += 1
    return n


def vision(br, bid):
    """Pictures through the bridge: three passes come as three images, pick at an object's label point names it,
    an orthographic view from above."""
    err, view, content = br.tool('render_view', look_at={'ids': [bid]}, passes=['color', 'labels', 'depth'], width=640, height=360)
    n = keep_images(content, 'assist_view')
    check(not err and n == 3, f'render_view color+labels+depth: {n} images ({str(view)[:80] if err else ""})')
    check(isinstance(view, dict) and 'png_base64' not in json.dumps(view), 'no base64 in the text part')
    obj = next((o for o in (view.get('objects') or []) if o.get('id') == bid), None) if isinstance(view, dict) else None
    check(obj is not None and obj.get('label_at'), f'the block is among the objects seen ({len(view.get("objects") or []) if isinstance(view, dict) else 0})')
    if obj:
        err, hit, _ = br.tool('pick', x=obj['label_at'][0], y=obj['label_at'][1])
        h = (hit.get('hits') or [{}])[0] if isinstance(hit, dict) else {}
        check(not err and h.get('id') == bid, f'pick at its label point gives the block ({h.get("kind")} {h.get("id")}, side {h.get("side")})')
    err, top, content = br.tool('render_view', ortho='top', look_at=AREA, passes=['color'])
    n = keep_images(content, 'assist_top')
    check(not err and n == 1 and isinstance(top, dict) and 'camera' in top, f'an orthographic view from above ({n} image)')
    err, body, _ = br.tool('render_view', dir='C:/Windows/Temp', passes=['color'])
    check(err and 'dir' in str(body), 'render_view into a folder of its choosing is refused')


def inside(path, folder):
    def real(x):
        return os.path.normcase(os.path.realpath(x.removeprefix('\\\\?\\')))
    return bool(path) and os.path.dirname(real(path)) == real(folder)


def refused(br, what, name, /, **args):
    err, body, _ = br.tool(name, **args)
    check(err, f'{what}: refused ({str(body)[:90]})')
    return str(body)


def refusals(br, ed, p):
    """Everything that would run a program, write where the assistant chooses, read outside the map folders or
    touch the person's saves and steps is refused before it reaches the editor's handlers."""
    refused(br, 'quit', 'quit')
    refused(br, 'a shot with a path of its own', 'shot', path='C:/Windows/Temp/x.png', inline=False)
    refused(br, 'opt nav_path (a program path)', 'opt', op='nav_path', path='C:/Windows/System32/calc.exe')
    refused(br, 'opt nav_build (runs that program)', 'opt', op='nav_build')
    refused(br, 'compile without op, with install', 'compile', install=True, launch=True)
    refused(br, 'compile start', 'compile', op='start')
    refused(br, 'build', 'build')
    vmf = fixlib.MAPS + '/assist_check/assist_check.vmf'
    refused(br, 'prefab export into an .exe', 'prefab', op='export', name='x', path='C:/Windows/Temp/x.exe')
    refused(br, 'prefab export over the open map', 'prefab', op='export', name='x', path=vmf)
    refused(br, 'heightmap pick_result outside', 'heightmap', op='pick_result', path='C:/Windows/Temp/h.png')
    refused(br, 'ready holes (runs the compiler)', 'ready', op='holes')
    refused(br, 'open with force', 'open', path=vmf, force=True)
    refused(br, 'open over UNC', 'open', path='\\\\127.0.0.1\\c$\\x.vmf')
    a = refused(br, 'open of a file outside the map folders', 'open', path='C:/Windows/win.ini')
    b = refused(br, 'open of a missing file outside', 'open', path='C:/Windows/no_such_file.ini')
    check(a == b, 'the refusal says nothing of whether a foreign file exists')
    refused(br, 'save', 'save')
    refused(br, 'save_as', 'save_as', path=vmf)
    refused(br, 'history goto', 'history', op='goto', index=0)
    refused(br, 'a field outside the schema', 'status', extra=1)

    # a step of the person's own is not the assistant's to take back
    u0 = ed.status()['undo']
    ed.call(cmd='place', **{'class': 'light', 'pos': [512.0, 512.0, 64.0], 'ground': False})
    check(ed.status()['undo'] == u0 + 1, 'the person placed a light')
    refused(br, 'undo over the person\'s step', 'undo')
    check(ed.status()['undo'] == u0 + 1, 'the person\'s step is still there')

    # a question to the person: only reading goes through until they answer
    ed.call(cmd='app', op='close')
    body = refused(br, 'an edit while the editor asks the person', 'place', **{'class': 'light', 'pos': [0.0, 0.0, 64.0], 'ground': False})
    check('waiting for the user' in body, 'the refusal says the editor is waiting for the user')
    check(not br.tool('status')[0], 'reading still answers')
    refused(br, 'app close over the open question', 'app', op='close')
    ed.call(cmd='app', op='answer', choice='cancel')
    check(ed.status().get('loaded'), 'the map stayed open')
    ed.call(cmd='undo')
    check(ed.status()['undo'] == u0, 'the person took the light back')


def keyed(p):
    s = socket.create_connection(('127.0.0.1', p['port']), timeout=10)
    s.sendall((json.dumps({'key': p['key'], 'cmd': 'status', 'id': 1}) + '\n').encode())
    r = s.makefile('rb')
    check(json.loads(r.readline())['ok'], 'a keyed connection answers')
    return s, r


def cut_off(ed, ptr):
    """«Отключить» closes every connection: what is sent after it never runs."""
    p = json.load(open(ptr, encoding='utf-8'))
    s, r = keyed(p)
    def lights():
        r = ed.call(cmd='list', **{'class': 'light'})
        return len(r.get('items', r.get('entities', [])))
    n0 = lights()
    ed.call(cmd='settings', set={'assist': False})
    until(lambda: not os.path.isfile(ptr), 10)
    try:
        s.sendall((json.dumps({'cmd': 'place', 'class': 'light', 'pos': [0.0, 0.0, 64.0], 'ground': False, 'id': 2}) + '\n').encode())
        line = r.readline()
    except OSError:
        line = b''
    check(not line or not json.loads(line)['ok'], f'a command after «Отключить» gets no answer or a refusal ({line[:60]!r})')
    time.sleep(1)
    check(lights() == n0, 'and nothing was placed')
    s.close()
    ed.call(cmd='settings', set={'assist': True})
    check(until(lambda: os.path.isfile(ptr), 10), 'access on again')


def silent(ed, ptr):
    """Twenty connections that never send the key: only a few are held, and only for a few seconds."""
    p = json.load(open(ptr, encoding='utf-8'))
    socks = []
    for _ in range(20):
        try:
            socks.append(socket.create_connection(('127.0.0.1', p['port']), timeout=10))
        except OSError:
            pass
    time.sleep(0.5)

    def closed(s):
        s.settimeout(0.2)
        try:
            return s.recv(1) == b''
        except socket.timeout:
            return False
        except OSError:
            return True
    early = sum(closed(s) for s in socks)
    check(early >= 12, f'past the limit the editor drops them at once ({early} of {len(socks)} closed)')
    check(until(lambda: all(closed(s) for s in socks), 12), 'the rest are dropped once the key wait runs out')
    for s in socks:
        s.close()
    s, _ = keyed(p)
    s.close()


def narrow(exe):
    """On a narrow window a long batch name is cut with «…» and both plate buttons stay inside the window."""
    ed = fixlib.Ed(exe, 'assist_narrow', extra_env={'WF_WINDOW': '900x640'})
    br = None
    try:
        ed.new_map('assist_narrow')
        ed.call(cmd='settings', set={'assist': True})
        ptr = fixlib.SB + '/lad/RustyHammer/assist.json'
        until(lambda: os.path.isfile(ptr), 15)
        br = Bridge(fixlib.env({'WF_ASSIST_EDITOR_IMAGE': 'rhfix.exe'}))
        br.rpc('initialize', {'protocolVersion': '2025-06-18', 'capabilities': {}, 'clientInfo': {'name': 'check', 'version': '1'}})
        check(not br.tool('batch_begin', label='очень длинное имя пакета, в котором помощник расписал всю свою работу по площадке, дорогам и домам')[0], 'a batch with a long name')
        check(until(lambda: ed.rect('assist:off') is not None, 10), 'the plate is up on the narrow window')
        ed.shot('plate_narrow')
        plate, undo, off = ed.rect('assist:plate'), ed.rect('assist:undo'), ed.rect('assist:off')
        print('  plate', plate, 'undo', undo, 'off', off)
        check(undo and off and max(undo[2], off[2]) <= 900 and plate[2] <= 900, 'both buttons and the plate fit the 900 wide window')
        br.tool('batch_end')
    finally:
        if br:
            br.close()
        ed.stop()


def main():
    global MCP
    if not os.path.isfile(MCP):
        sys.exit(f'FAIL WF_MCP_EXE does not name the bridge: {MCP!r}')
    exe = fixlib.setup({'assist': True})
    beside = os.path.join(os.path.dirname(exe), 'wfedit-mcp.exe')
    shutil.copy2(MCP, beside)
    ed = fixlib.Ed(exe, 'assist')
    br = None
    try:
        ed.new_map('assist_check')
        data = fixlib.SB + '/lad/RustyHammer'
        ptr = data + '/assist.json'
        check(until(lambda: os.path.isfile(ptr), 15), 'assist.json written once access is on')
        p = json.load(open(ptr, encoding='utf-8'))
        check(p['pid'] == ed.proc.pid and p['port'] > 0 and len(p['key']) >= 32, f'pointer names this editor: pid {p["pid"]}, port {p["port"]}')
        home = data + '/assist-bridge/wfedit-mcp.exe'
        check(os.path.isfile(home) and open(home, 'rb').read() == open(beside, 'rb').read(), 'the bridge is copied into its own folder, apart from the assistant\'s files')
        # from here on the client runs the bridge from there, as the copied settings say
        MCP = home

        # a program without the key gets nothing
        s = socket.create_connection(('127.0.0.1', p['port']), timeout=10)
        s.sendall(b'{"cmd":"status","id":1}\n')
        r = json.loads(s.makefile('rb').readline())
        check(not r['ok'] and 'key' in r['error'], f'no key: refused ({r["error"][:60]})')
        s.close()

        br = Bridge(fixlib.env({'WF_ASSIST_EDITOR_IMAGE': 'rhfix.exe'}))
        init = br.rpc('initialize', {'protocolVersion': '2025-06-18', 'capabilities': {}, 'clientInfo': {'name': 'check', 'version': '1'}})
        check(init['result']['serverInfo']['name'] == 'rusty-hammer', 'initialize answered')
        br.rpc('notifications/initialized', notify=True)
        tools = br.rpc('tools/list')['result']['tools']
        names = {t['name'] for t in tools}
        print(f'  {len(tools)} tools')
        os.makedirs(fixlib.SHOTS, exist_ok=True)
        ops = {t['name']: (t['inputSchema'].get('properties', {}).get('op') or {}).get('enum') for t in tools}
        json.dump(ops, open(fixlib.SHOTS + '/assist_tools.json', 'w', encoding='utf-8'), ensure_ascii=False, indent=1)
        check(len(tools) > 60 and {'brush', 'disp', 'face', 'io', 'mech', 'shape', 'batch_begin', 'undo_batch'} <= names, 'the list comes from the editor and is whole')
        check('quit' not in names and 'crash_test' not in names, 'quit and crash_test are not offered')
        check(until(lambda: (ed.rect('assist:plate') is not None), 10), 'the plate is up while the assistant is connected')

        err, st, _ = br.tool('status')
        check(not err and st.get('loaded'), 'status through the bridge')
        undo0 = st['undo']

        err, body, _ = br.tool('quit')
        check(err and 'not available' in str(body), f'quit refused: {str(body)[:70]}')
        refusals(br, ed, p)

        err, body, _ = br.tool('batch_begin', label='три лампы')
        check(not err, f'batch_begin: {body}')
        ids = []
        for i in range(3):
            err, body, _ = br.tool('place', **{'class': 'light', 'pos': [64.0 * i, 0.0, 64.0], 'ground': False})
            check(not err, f'place light {i}: {str(body)[:80]}')
            if not err:
                ids.append(body.get('id') if isinstance(body, dict) else None)
        err, body, _ = br.tool('window_shot', inline=False)
        if not err and isinstance(body, dict):
            os.makedirs(fixlib.SHOTS, exist_ok=True)
            shutil.copy2(body['path'], fixlib.SHOTS + '/assist_plate_in_batch.png')
        err, body, _ = br.tool('batch_end')
        check(not err, f'batch_end: {body}')
        st = ed.status()
        check(st['undo'] == undo0 + 1, f'three places are one undo step ({undo0} -> {st["undo"]})')
        hist = ed.call(cmd='history')
        top = json.dumps(hist, ensure_ascii=False)
        check('Помощник: три лампы' in top, 'the step is named as the assistant\'s')

        err, body, content = br.tool('window_shot')
        img = [c for c in content if c['type'] == 'image']
        check(not err and img and isinstance(body, dict) and inside(body.get('path', ''), data + '/assist'), f'window_shot without a path: into the assistant folder, back as an image ({body.get("path") if isinstance(body, dict) else body})')
        if not err and isinstance(body, dict):
            os.makedirs(fixlib.SHOTS, exist_ok=True)
            shutil.copy2(body['path'], fixlib.SHOTS + '/assist_plate_batch.png')
        err, body, _ = br.tool('shot', width=640, height=360)
        check(not err and isinstance(body, dict) and os.path.isfile(body.get('path', '')), 'shot of the view')

        err, body, _ = br.tool('undo_batch')
        check(not err, f'undo_batch: {body}')
        st = ed.status()
        check(st['undo'] == undo0, f'one undo takes the batch back ({st["undo"]})')
        lights = ed.call(cmd='list', **{'class': 'light'})
        n = len(lights.get('items', lights.get('entities', []))) if isinstance(lights, dict) else -1
        check(n == 0, f'no light left after the undo ({n})')

        scene(br, ed)

        # a batch left open closes when the assistant goes
        br.tool('batch_begin', label='брошено')
        br.tool('place', **{'class': 'light', 'pos': [0.0, 128.0, 64.0], 'ground': False})
        br.close()
        br = None
        check(until(lambda: ed.rect('assist:plate') is None, 10), 'the plate goes when the assistant disconnects')
        br = Bridge(fixlib.env({'WF_ASSIST_EDITOR_IMAGE': 'rhfix.exe'}))
        br.rpc('initialize', {'protocolVersion': '2025-06-18', 'capabilities': {}, 'clientInfo': {'name': 'check', 'version': '1'}})
        err, body, _ = br.tool('batch_begin', label='снова')
        check(not err, f'the batch closed by itself: a new one opens ({str(body)[:60]})')
        br.tool('batch_end')
        ed.shot('plate_after')

        # «Отключить» turns access off and removes the pointer
        ed.call(cmd='settings', set={'assist': False})
        check(until(lambda: not os.path.isfile(ptr), 10), 'access off: assist.json removed')
        err, body, _ = br.tool('status')
        check(err and 'not running or assistant access is off' in str(body), f'the bridge says so plainly: {str(body)[:70]}')
        # a newer build beside the editor while the old bridge runs from the assistant folder: it is moved aside
        with open(beside, 'ab') as f:
            f.write(b'\0newer')
        ed.call(cmd='settings', set={'assist': True})
        check(until(lambda: os.path.isfile(ptr), 10), 'access on again')
        aside = [n for n in os.listdir(data + '/assist-bridge') if n.startswith('wfedit-mcp.old-')]
        check(open(home, 'rb').read() == open(beside, 'rb').read() and len(aside) == 1, f'the running bridge is moved aside and the new one put in place ({aside})')
        err, body, _ = br.tool('status')
        check(not err, 'the bridge finds the editor again')
        br.close()
        br = Bridge(fixlib.env({'WF_ASSIST_EDITOR_IMAGE': 'rhfix.exe'}))
        br.rpc('initialize', {'protocolVersion': '2025-06-18', 'capabilities': {}, 'clientInfo': {'name': 'check', 'version': '1'}})
        err, body, _ = br.tool('status')
        check(not err, 'the new bridge from the same path works')
        ed.call(cmd='settings', set={'assist': False})
        until(lambda: not os.path.isfile(ptr), 10)
        ed.call(cmd='settings', set={'assist': True})
        check(until(lambda: os.path.isfile(ptr), 10) and not [n for n in os.listdir(data + '/assist-bridge') if n.startswith('wfedit-mcp.old-')], 'the old one is gone on the next turn-on')
        cut_off(ed, ptr)
        silent(ed, ptr)
    finally:
        if br:
            br.close()
        ed.stop()
    narrow(exe)
    fixlib.finish()


if __name__ == '__main__':
    main()
