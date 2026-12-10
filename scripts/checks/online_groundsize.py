"""End-to-end localhost QA for Online «Размер земли» (selective Online parity).

Starts an isolated rh-server and runs one editor window at a time via ownport.py
(isolated temp sandbox, profiles, and ports; never touches real maps, VPS, user
profiles, or game directories), alongside a headless protocol watcher to assert
wire-level atomicity and single-transaction semantics:

- Small multi-tile map (4x2 = 8 tiles) with standard 6-slab sky box and a
  sculpted+painted surviving tile;
- Grow via actual UI card control (+1 column) and realistic multi-tile strip
  (+2 rows = 10 tiles = 70 leased IDs in one atomic transaction);
- Shrink via actual UI card control (-1 column);
- Assert selected rectangle bounds, sky geometry, surviving sculpted/painted tile
  heights and blend alphas, and single full-solid server transaction per action;
- Ctrl+Z undo and Ctrl+Y redo over the same strict shared path;
- Compare server state with a second editor client (sequential window);
- Save and fresh reopen check;
- Viewer role refusal (zero server mutations);
- Legacy v5 mock server (`LegacyV5RoomServer`, Welcome without `caps`) refuses only
  «Размер земли» while ordinary editing still succeeds with normal v5 Ops (omitting
  `strict_base`); a real legacy v5 server binary still needs to be tested independently.

Usage:
    python -I scripts/checks/online_groundsize.py [scale]
Env:
    WF_COLLAB_EXE   path to built rusty-hammer.exe
    RH_SERVER_EXE   path to built rh-server.exe
    WF_SANDBOX      optional isolated scratch directory (defaults to a fresh temp dir)
"""
import json
import os
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ.setdefault('WF_WINDOW', '1280x800')

if not os.environ.get('WF_SANDBOX'):
    os.environ['WF_SANDBOX'] = tempfile.mkdtemp(prefix='rh_online_groundsize_').replace('\\', '/')

import collablib as L  # noqa: E402
from collablib import Ed, check, until  # noqa: E402
import srvlib as S  # noqa: E402
import terrain_h  # noqa: E402

SCALE = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
L.CONTROL = range(42760, 42780)
L.SERVE = range(42780, 42800)
S.PORTS = range(42800, 42820)
NAME = f'online_groundsize_{SCALE}'

TILE = 512
WALL = 16
SKY = 'TOOLS/TOOLSSKYBOX'
NODRAW = 'TOOLS/TOOLSNODRAW'
GROUND_MAT = 'NATURE/BLENDGRASSGRAVEL001A'


def fmt_box_solid(sid, side_ids, lo, hi, mat, disp_side0=None):
    x0, y0, z0 = lo
    x1, y1, z1 = hi
    planes = [
        ((x0, y1, z1), (x1, y1, z1), (x1, y0, z1), '[1 0 0 0] 0.25', '[0 -1 0 0] 0.25', mat),
        ((x0, y0, z0), (x1, y0, z0), (x1, y1, z0), '[1 0 0 0] 0.25', '[0 -1 0 0] 0.25', NODRAW if mat != SKY else SKY),
        ((x0, y1, z1), (x0, y0, z1), (x0, y0, z0), '[0 1 0 0] 0.25', '[0 0 -1 0] 0.25', NODRAW if mat != SKY else SKY),
        ((x1, y1, z0), (x1, y0, z0), (x1, y0, z1), '[0 1 0 0] 0.25', '[0 0 -1 0] 0.25', NODRAW if mat != SKY else SKY),
        ((x1, y1, z1), (x0, y1, z1), (x0, y1, z0), '[1 0 0 0] 0.25', '[0 0 -1 0] 0.25', NODRAW if mat != SKY else SKY),
        ((x1, y0, z0), (x0, y0, z0), (x0, y0, z1), '[1 0 0 0] 0.25', '[0 0 -1 0] 0.25', NODRAW if mat != SKY else SKY),
    ]
    out = [f'\tsolid\n\t{{\n\t\t"id" "{sid}"\n']
    for k, (a, b, c, u, v, m) in enumerate(planes):
        side_mat = mat if mat in (SKY, NODRAW) else (mat if k == 0 else NODRAW)
        extra = disp_side0 if (k == 0 and disp_side0) else ''
        out.append(
            f'\t\tside\n\t\t{{\n'
            f'\t\t\t"id" "{side_ids[k]}"\n'
            f'\t\t\t"plane" "({a[0]} {a[1]} {a[2]}) ({b[0]} {b[1]} {b[2]}) ({c[0]} {c[1]} {c[2]})"\n'
            f'\t\t\t"material" "{side_mat}"\n'
            f'\t\t\t"uaxis" "{u}"\n'
            f'\t\t\t"vaxis" "{v}"\n'
            f'\t\t\t"rotation" "0"\n'
            f'\t\t\t"lightmapscale" "16"\n'
            f'\t\t\t"smoothing_groups" "0"\n'
            f'{extra}'
            f'\t\t}}\n'
        )
    out.append('\t}\n')
    return ''.join(out)


def dispinfo_block(x0, y0, z1, sculpted=False):
    nrm_row = ' '.join(['0 0 1'] * 9)
    off_row = ' '.join(['0 0 0'] * 9)
    zero_row = ' '.join(['0'] * 9)
    nrm_lines = ''.join(f'\t\t\t\t\t"row{r}" "{nrm_row}"\n' for r in range(9))
    off_lines = ''.join(f'\t\t\t\t\t"row{r}" "{off_row}"\n' for r in range(9))
    dist_rows = []
    alpha_rows = []
    for r in range(9):
        if sculpted and 2 <= r <= 6:
            d = [0, 0, 24, 48, 64, 48, 24, 0, 0]
            a = [0, 0, 90, 180, 220, 180, 90, 0, 0]
            dist_rows.append(' '.join(str(v) for v in d))
            alpha_rows.append(' '.join(str(v) for v in a))
        else:
            dist_rows.append(zero_row)
            alpha_rows.append(zero_row)
    dist_lines = ''.join(f'\t\t\t\t\t"row{r}" "{dist_rows[r]}"\n' for r in range(9))
    alpha_lines = ''.join(f'\t\t\t\t\t"row{r}" "{alpha_rows[r]}"\n' for r in range(9))
    return (
        f'\t\t\tdispinfo\n\t\t\t{{\n'
        f'\t\t\t\t"power" "3"\n'
        f'\t\t\t\t"startposition" "[{x0} {y0} {z1}]"\n'
        f'\t\t\t\t"flags" "0"\n'
        f'\t\t\t\t"elevation" "0"\n'
        f'\t\t\t\t"subdiv" "0"\n'
        f'\t\t\t\tnormals\n\t\t\t\t{{\n{nrm_lines}\t\t\t\t}}\n'
        f'\t\t\t\tdistances\n\t\t\t\t{{\n{dist_lines}\t\t\t\t}}\n'
        f'\t\t\t\toffsets\n\t\t\t\t{{\n{off_lines}\t\t\t\t}}\n'
        f'\t\t\t\toffset_normals\n\t\t\t\t{{\n{nrm_lines}\t\t\t\t}}\n'
        f'\t\t\t\talphas\n\t\t\t\t{{\n{alpha_lines}\t\t\t\t}}\n'
        f'\t\t\t\ttriangle_tags\n\t\t\t\t{{\n\t\t\t\t}}\n'
        f'\t\t\t\tallowed_verts\n\t\t\t\t{{\n\t\t\t\t\t"10" "-1 -1 -1 -1 -1 -1 -1 -1 -1 -1"\n\t\t\t\t}}\n'
        f'\t\t\t}}\n'
    )


def build_small_map():
    """4x2 multi-tile ground ([-1024..1024] x [-512..512]), standard 6-slab sky box, sculpted+painted SW tile."""
    lo = (-1024, -512, -64)
    hi = (1024, 512, 2048)
    nid = 10

    def alloc7():
        nonlocal nid
        s = nid
        sides = list(range(nid + 1, nid + 7))
        nid += 7
        return s, sides

    solids = []
    # 6 sky shell slabs matching newmap::shell_boxes
    shell_specs = [
        ((lo[0] - WALL, lo[1] - WALL, hi[2]), (hi[0] + WALL, hi[1] + WALL, hi[2] + WALL), SKY),
        ((lo[0] - WALL, lo[1] - WALL, lo[2] - WALL), (hi[0] + WALL, hi[1] + WALL, lo[2]), NODRAW),
        ((lo[0] - WALL, lo[1] - WALL, lo[2]), (lo[0], hi[1] + WALL, hi[2]), SKY),
        ((hi[0], lo[1] - WALL, lo[2]), (hi[0] + WALL, hi[1] + WALL, hi[2]), SKY),
        ((lo[0], lo[1] - WALL, lo[2]), (hi[0], lo[1], hi[2]), SKY),
        ((lo[0], hi[1], lo[2]), (hi[0], hi[1] + WALL, hi[2]), SKY),
    ]
    for a, b, m in shell_specs:
        s, sides = alloc7()
        solids.append(fmt_box_solid(s, sides, a, b, m))

    # 4x2 ground tiles; tile (-1024, -512) is pre-sculpted and pre-painted
    for ix in range(-2, 2):
        for iy in range(-1, 1):
            x0, y0 = ix * TILE, iy * TILE
            s, sides = alloc7()
            sculpted = (ix == -2 and iy == -1)
            solids.append(fmt_box_solid(s, sides, (x0, y0, -64), (x0 + TILE, y0 + TILE, 0), GROUND_MAT, dispinfo_block(x0, y0, 0, sculpted)))

    ents = (
        'entity\n{\n'
        '\t"id" "500"\n'
        '\t"classname" "info_player_start"\n'
        '\t"angles" "0 0 0"\n'
        '\t"origin" "-768 -256 72"\n'
        '}\n'
        'entity\n{\n'
        '\t"id" "501"\n'
        '\t"classname" "light_environment"\n'
        '\t"_ambient" "200 210 230 120"\n'
        '\t"_light" "255 245 225 400"\n'
        '\t"angles" "0 45 0"\n'
        '\t"pitch" "-45"\n'
        '\t"origin" "-768 -256 512"\n'
        '}\n'
    )
    return (
        'versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
        'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n'
        + ''.join(solids)
        + '}\n'
        + ents
    )


def parse_ground_summary(vmf_text):
    """Extracts sorted ground tile XY cells, sky box XY bounds, and sculpted/painted SW tile rows."""
    t_norm = vmf_text.replace('\r\n', '\n')
    tiles = []
    sky_x_thin = []
    sky_y_thin = []
    sw_dist = None
    sw_alpha = None
    for m in re.finditer(r'\tsolid\n\t\{.*?\n\t\}\n', t_norm, flags=re.S):
        blk = m.group(0)
        xs, ys, zs = [], [], []
        for pm in re.finditer(r'"plane" "([^"]+)"', blk):
            for cm in re.finditer(r'\(([^)]+)\)', pm.group(1)):
                c = [float(v) for v in cm.group(1).split()]
                if len(c) == 3:
                    xs.append(c[0])
                    ys.append(c[1])
                    zs.append(c[2])
        if not xs:
            continue
        lo = (round(min(xs)), round(min(ys)), round(min(zs)))
        hi = (round(max(xs)), round(max(ys)), round(max(zs)))
        if 'dispinfo' in blk:
            tiles.append((lo[0], lo[1], hi[0], hi[1]))
            if lo[0] == -1024 and lo[1] == -512:
                sw_dist = terrain_h._rows(blk, 'distances')
                sw_alpha = terrain_h._rows(blk, 'alphas')
        elif SKY in blk:
            dx, dy, dz = hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]
            if dx < dy and dx < dz:
                sky_x_thin.append((lo[0], hi[0]))
            elif dy < dx and dy < dz:
                sky_y_thin.append((lo[1], hi[1]))
    tiles.sort()
    sky_xy = None
    if len(sky_x_thin) == 2 and len(sky_y_thin) == 2:
        sky_x_thin.sort()
        sky_y_thin.sort()
        sky_xy = ([sky_x_thin[0][1], sky_y_thin[0][1]], [sky_x_thin[1][0], sky_y_thin[1][0]])
    return {'tiles': tiles, 'count': len(tiles), 'sky_xy': sky_xy, 'sw_dist': sw_dist, 'sw_alpha': sw_alpha}


class LegacyV5RoomServer:
    """Minimal plain-TCP v5 room server that omits `caps` in Welcome."""

    def __init__(self, vmf_text):
        self.vmf_bytes = vmf_text.encode('utf-8')
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.sock.bind(('127.0.0.1', 0))
        self.sock.listen(4)
        self.port = self.sock.getsockname()[1]
        self.ops = []
        self.stop_ev = threading.Event()
        self.seq = 0
        self.thread = threading.Thread(target=self._run, daemon=True)
        self.thread.start()

    def _run(self):
        self.sock.settimeout(0.2)
        while not self.stop_ev.is_set():
            try:
                conn, _ = self.sock.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            threading.Thread(target=self._handle, args=(conn,), daemon=True).start()

    def _handle(self, conn):
        try:
            conn.settimeout(5.0)
            S.write_frame(conn, {
                't': 'challenge',
                'proto': 5,
                'build': '0.1.0 legacy-v5',
                'nonce': '0123456789abcdef',
                'map': 'legacy.vmf',
                'mode': 'code',
                'server_name': '',
            })
            kind, msg = S.read_frame(conn)
            if kind != 'msg' or msg.get('t') != 'hello':
                return
            # Welcome intentionally omits `caps` (older v5 server).
            S.write_frame(conn, {
                't': 'welcome',
                'you': {'id': 1, 'name': msg.get('name', 'L'), 'color': [235, 87, 70], 'user': '', 'role': 'editor'},
                'line': 'legacy-v5-line',
                'seq': self.seq,
                'lease': [100000, 362144],
                'peers': [],
                'holds': [],
                'packs': [],
                'caught_up': None,
            })
            S.write_frame(conn, {'t': 'map', 'seq': self.seq, 'name': 'legacy.vmf', 'bytes': len(self.vmf_bytes), 'asides': {}})
            S.write_frame(conn, self.vmf_bytes, kind=1)
            while not self.stop_ev.is_set():
                try:
                    kind, msg = S.read_frame(conn)
                except socket.timeout:
                    continue
                if kind != 'msg':
                    continue
                t = msg.get('t')
                if t == 'ping':
                    S.write_frame(conn, {'t': 'ping'})
                elif t == 'bye':
                    break
                elif t == 'op':
                    self.ops.append(msg)
                    self.seq += 1
                    S.write_frame(conn, {'t': 'ack', 'op': msg['op'], 'seq': self.seq})
        except OSError:
            pass
        finally:
            try:
                conn.close()
            except OSError:
                pass

    def close(self):
        self.stop_ev.set()
        try:
            self.sock.close()
        except OSError:
            pass


def cli(F, *words):
    return subprocess.run([F.exe, *words], capture_output=True, timeout=30).stdout.decode('utf-8', 'replace')


def code_of(t):
    return t.split('):', 1)[1].split()[0] if '):' in t else ''


def connect(ed, F, user, password, invite=None):
    until(f'{ed.who} up', lambda: ed.call(cmd='app', op='state') is not None, 120)
    ed.collab('server', addr=f'127.0.0.1:{F.port}', user=user, password=password, invite=invite)
    until(f'{ed.who} asks to trust', lambda: ed.st()['phase'] in ('trust', 'live'), 60)
    if ed.st()['phase'] == 'trust':
        ed.collab('trust', yes=True)
    s = until(f'{ed.who} live', lambda: (lambda st: st['phase'] == 'live' and st)(ed.st()), 120)
    until(f'{ed.who} scene', lambda: ed.call(cmd='status').get('loaded'), 120)
    r = until(f'{ed.who} server window', lambda: ed.rect('together:panel'), 10)
    if r:
        ed.inp({'move': [r[2] - 22, r[1] + 21]}, {'wait': 2}, {'click': 'left'}, frames=6)
        until(f'{ed.who} window closed', lambda: not ed.rect('together:panel'), 5)
    return s


def save_copy_text(ed, tag):
    p = f'{L.W}/{ed.who}_{tag}.vmf'
    ed.collab('save_copy', path=p)
    return open(p, encoding='utf-8', errors='replace').read()


def drain_applied(client):
    out = []
    while True:
        try:
            m = client.q.get_nowait()
        except Exception:  # noqa: BLE001
            break
        if m.get('t') == 'applied':
            out.append(m)
    return out


def wait_applied(client, want_seq, timeout=15):
    got = []
    t0 = time.time()
    while time.time() - t0 < timeout:
        for m in drain_applied(client):
            got.append(m)
            if m['seq'] >= want_seq:
                return got
        time.sleep(0.05)
    return got


def main():
    # One editor window at a time (sequential owner / peer / viewer / legacy / reopen).
    L.init(NAME, 'groundsize', editors=1)
    S.SB = L.W
    base_vmf = build_small_map()
    base_sum = parse_ground_summary(base_vmf)
    check(base_sum['count'] == 8 and base_sum['sky_xy'] == [[-1024, -512], [1024, 512]], f'initial map has 8 tiles and tight sky: {base_sum["sky_xy"]}')
    check(any(v != '0' for row in base_sum['sw_dist'] for v in row.split()) and any(v != '0' for row in base_sum['sw_alpha'] for v in row.split()), 'SW tile starts sculpted and painted')

    F = S.Folder('server', base_vmf, map_name='groundsize', autosave=600)
    F.start()
    owner_code = F.owner_code()
    peer_code = code_of(cli(F, 'invite', 'editor'))
    watch_code = code_of(cli(F, 'invite', 'viewer'))
    viewer_code = code_of(cli(F, 'invite', 'viewer'))
    check(bool(owner_code and peer_code and watch_code and viewer_code), 'server created owner, editor, and viewer invitations')

    watcher = S.Client(F.port, 'Наблюдатель', 'watch-pass-1', invite=watch_code)
    check(bool(watcher.welcome and watcher.welcome.get('caps', {}).get('ground_size')), f'server advertises caps.ground_size in Welcome: {watcher.welcome and watcher.welcome.get("caps")}')

    ed = None
    legacy_srv = None
    try:
        # ------------------------------------------------------------ 1) Owner: grow (+1 col UI click), realistic strip (+2 rows), shrink (-1 col UI click), undo, redo
        ed = Ed('owner', scale=SCALE)
        st = connect(ed, F, 'Аня', 'owner-pass-1', owner_code)
        check(st.get('caps', {}).get('ground_size') is True, f'editor reports server caps.ground_size=true: {st.get("caps")}')

        gs0 = ed.call(cmd='ground_sel', op='select', all=True)
        check(gs0['count'] == 8 and gs0['piece'] == {'lo': [-1024.0, -512.0], 'hi': [1024.0, 512.0]}, f'selected 4x2 piece bounds: {gs0.get("piece")}')
        check(until('size more button', lambda: ed.rect('ground:size:more:0'), 10) is not None, 'card shows «Размер» + control')

        # 1a) Grow east by +1 column via actual UI card button click
        seq0 = ed.st()['seq']
        drain_applied(watcher)
        ed.click('ground:size:more:0', frames=8)
        check(ed.quiet(15) and until('seq +1', lambda: ed.st()['seq'] == seq0 + 1, 15) is not None, 'UI +1 column grow confirmed in one seq step')
        app1 = wait_applied(watcher, seq0 + 1)
        check(len(app1) == 1 and all(it['key']['k'] == 'solid' for it in app1[0]['items']), f'grow arrived as ONE full-solid transaction ({len(app1)} msg, {len(app1[0]["items"]) if app1 else 0} items)')
        gs1 = ed.call(cmd='ground_sel', op='info')
        sum1 = parse_ground_summary(save_copy_text(ed, 'grow1'))
        check(gs1['count'] == 10 and gs1['piece'] == {'lo': [-1024.0, -512.0], 'hi': [1536.0, 512.0]}, f'selected bounds updated to 5x2: {gs1.get("piece")}')
        check(sum1['count'] == 10 and sum1['sky_xy'] == [[-1024, -512], [1536, 512]], f'sky expanded with ground: {sum1["sky_xy"]}')
        check(sum1['sw_dist'] == base_sum['sw_dist'] and sum1['sw_alpha'] == base_sum['sw_alpha'], 'surviving sculpted and painted tile preserved after grow')

        # 1b) Realistic strip grow: +2 rows north (+10 tiles = 70 IDs + 6 sky slabs = 16 solids in ONE transaction)
        seq1 = ed.st()['seq']
        drain_applied(watcher)
        r_strip = ed.call(cmd='ground_sel', op='size', lo=[-1024.0, -512.0], hi=[1536.0, 1536.0])
        check(r_strip['size']['added'] == 10 and ed.quiet(15) and until('strip seq +1', lambda: ed.st()['seq'] == seq1 + 1, 15) is not None, f'realistic 10-tile strip grow committed: {r_strip.get("size")}')
        app_strip = wait_applied(watcher, seq1 + 1)
        check(len(app_strip) == 1 and len(app_strip[0]['items']) == 16 and all(it['key']['k'] == 'solid' for it in app_strip[0]['items']), f'10-tile strip + 6 sky slabs in ONE full-solid transaction ({len(app_strip[0]["items"]) if app_strip else 0} items)')
        sum_strip = parse_ground_summary(save_copy_text(ed, 'strip'))
        check(sum_strip['count'] == 20 and sum_strip['sky_xy'] == [[-1024, -512], [1536, 1536]], f'strip bounds and sky match 5x4: {sum_strip["count"]} tiles, sky {sum_strip["sky_xy"]}')
        check(sum_strip['sw_dist'] == base_sum['sw_dist'] and sum_strip['sw_alpha'] == base_sum['sw_alpha'], 'surviving sculpted and painted tile preserved after realistic strip grow')

        # 1c) Shrink east by -1 column via actual UI card button click (removes 4 tiles + updates 6 sky slabs)
        seq2 = ed.st()['seq']
        drain_applied(watcher)
        ed.click('ground:size:less:0', frames=8)
        check(ed.quiet(15) and until('shrink seq +1', lambda: ed.st()['seq'] == seq2 + 1, 15) is not None, 'UI -1 column shrink confirmed in one seq step')
        app2 = wait_applied(watcher, seq2 + 1)
        check(len(app2) == 1 and all(it['key']['k'] == 'solid' for it in app2[0]['items']), f'shrink arrived as ONE full-solid transaction ({len(app2[0]["items"]) if app2 else 0} items)')
        gs2 = ed.call(cmd='ground_sel', op='info')
        sum2 = parse_ground_summary(save_copy_text(ed, 'shrink'))
        check(gs2['count'] == 16 and gs2['piece'] == {'lo': [-1024.0, -512.0], 'hi': [1024.0, 1536.0]}, f'selected bounds shrank to 4x4: {gs2.get("piece")}')
        check(sum2['count'] == 16 and sum2['sky_xy'] == [[-1024, -512], [1024, 1536]], f'sky shrank with ground: {sum2["sky_xy"]}')
        check(sum2['sw_dist'] == base_sum['sw_dist'] and sum2['sw_alpha'] == base_sum['sw_alpha'], 'surviving sculpted and painted tile preserved after shrink')

        # 1d) Undo (Ctrl+Z) then Redo (Ctrl+Y)
        seq3 = ed.st()['seq']
        drain_applied(watcher)
        ed.ctrl('z', frames=10)
        check(ed.quiet(15) and until('undo seq +1', lambda: ed.st()['seq'] == seq3 + 1, 15) is not None, 'Ctrl+Z undo committed in one strict step')
        app_undo = wait_applied(watcher, seq3 + 1)
        check(len(app_undo) == 1 and all(it['key']['k'] == 'solid' for it in app_undo[0]['items']), 'undo went as ONE full-solid transaction')
        sum_undo = parse_ground_summary(save_copy_text(ed, 'undo'))
        check(sum_undo['count'] == 20 and sum_undo['sky_xy'] == [[-1024, -512], [1536, 1536]], f'undo restored 20 tiles and sky: {sum_undo["count"]}, {sum_undo["sky_xy"]}')
        check(sum_undo['sw_dist'] == base_sum['sw_dist'] and sum_undo['sw_alpha'] == base_sum['sw_alpha'], 'surviving tile preserved across undo')

        seq4 = ed.st()['seq']
        drain_applied(watcher)
        ed.ctrl('y', frames=10)
        check(ed.quiet(15) and until('redo seq +1', lambda: ed.st()['seq'] == seq4 + 1, 15) is not None, 'Ctrl+Y redo committed in one strict step')
        app_redo = wait_applied(watcher, seq4 + 1)
        check(len(app_redo) == 1 and all(it['key']['k'] == 'solid' for it in app_redo[0]['items']), 'redo went as ONE full-solid transaction')
        sum_redo = parse_ground_summary(save_copy_text(ed, 'redo'))
        check(sum_redo == sum2, 'redo restored exact post-shrink tiles, sky, and surviving sculpted/painted tile')

        # Save on server and record Owner digest before closing Owner window.
        owner_digest = ed.digest()
        ed.collab('save')
        check(until('server saved', lambda: (ed.st().get('saved') or {}).get('seq') == seq4 + 1, 20) is not None, 'server saved final groundsize state')
        ed.kill()
        ed = None

        # ------------------------------------------------------------ 2) Second client (sequential window) compares geometry & digest
        ed = Ed('peer', scale=SCALE)
        connect(ed, F, 'Боря', 'peer-pass-1', peer_code)
        peer_digest = ed.digest()
        peer_sum = parse_ground_summary(save_copy_text(ed, 'peer'))
        check(peer_digest == owner_digest, f'second client digest matches owner ({peer_digest[:12]} == {owner_digest[:12]})')
        check(peer_sum == sum2, f'second client geometry matches owner ({peer_sum["count"]} tiles, sky {peer_sum["sky_xy"]})')
        ed.kill()
        ed = None

        # ------------------------------------------------------------ 3) Viewer refusal (sequential window)
        ed = Ed('viewer', scale=SCALE)
        connect(ed, F, 'Зритель', 'viewer-pass-1', viewer_code)
        ed.call(cmd='ground_sel', op='select', all=True)
        seq_v0 = ed.st()['seq']
        ok_v, err_v = ed.try_call(cmd='ground_sel', op='size', lo=[-1024.0, -512.0], hi=[1536.0, 1536.0])
        check(not ok_v, f'viewer ground_sel size refused: {err_v}')
        check(ed.st()['seq'] == seq_v0 and ed.digest() == owner_digest, 'viewer refusal left server seq and map unchanged')
        ed.kill()
        ed = None

        # ------------------------------------------------------------ 4) Stop server, verify saved file, restart and fresh reopen
        F.stop()
        saved_sum = parse_ground_summary(F.saved_text())
        check(saved_sum == sum2, f'saved server VMF matches final geometry ({saved_sum["count"]} tiles, sky {saved_sum["sky_xy"]})')

        F.start()
        ed = Ed('reopen', scale=SCALE)
        connect(ed, F, 'Аня', 'owner-pass-1')
        reopen_sum = parse_ground_summary(save_copy_text(ed, 'reopen'))
        check(ed.digest() == owner_digest and reopen_sum == sum2, 'fresh reopen after server restart preserves exact geometry, sky, and surviving tile')
        ed.kill()
        ed = None

        # ------------------------------------------------------------ 5) Legacy v5 server (missing `caps`) refuses only «Размер земли» and keeps normal editing
        legacy_srv = LegacyV5RoomServer(base_vmf)
        ed = Ed('legacy', scale=SCALE)
        ed.join('Легаси', legacy_srv.port)
        st_l = ed.st()
        check(st_l.get('caps', {}).get('ground_size') is False, f'legacy v5 server reports caps.ground_size=false: {st_l.get("caps")}')
        ed.call(cmd='ground_sel', op='select', all=True)
        ok_l, err_l = ed.try_call(cmd='ground_sel', op='size', lo=[-1024.0, -512.0], hi=[1536.0, 512.0])
        check(not ok_l and 'Размер земли' in err_l, f'legacy v5 server refuses ground_sel size cleanly: {err_l}')
        check(len(legacy_srv.ops) == 0, f'legacy v5 server received zero Ops on refused resize ({len(legacy_srv.ops)})')
        # Ordinary edit still works on legacy v5 server and sends normal Op without strict_base.
        ed.call(cmd='set', ids=[500], kv={'targetname': 'legacy_ok'})
        check(until('legacy normal op', lambda: len(legacy_srv.ops) == 1, 15) is not None, 'ordinary edit still works on legacy v5 server')
        check('strict_base' not in legacy_srv.ops[0], f'normal Op omits strict_base on legacy v5 wire: {list(legacy_srv.ops[0].keys())}')
        ed.kill()
        ed = None
    finally:
        if ed is not None:
            ed.kill()
        if legacy_srv is not None:
            legacy_srv.close()
        if F.proc is not None and F.proc.poll() is None:
            F.stop()
    L.finish(NAME)


if __name__ == '__main__':
    main()
