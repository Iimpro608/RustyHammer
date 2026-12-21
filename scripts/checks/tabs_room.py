"""Tabs and «Онлайн», by real input and shortcuts:
An editor with a local map open joins a room on a headless server on 127.0.0.1 alongside a remote
partner editor. The user switches between Online and the local map with Ctrl+Tab and tab clicks,
copies a mixed block+prop construction from the local map and pastes it into Online (Ctrl+C/Ctrl+V),
verifies fresh IDs, positions, partner replication, single Ctrl+Z undo, independent undo histories,
and verifies a remote partner's edit that arrived while away appears on return while the local map
remains unchanged. Also verifies Online → local copy/paste isolation and explicit leave confirmation.

    WF_SANDBOX=<scratch> WF_COLLAB_EXE=<editor> python -I scripts/checks/tabs_room.py [scale]
"""
import hashlib, os, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as C  # noqa: E402

C.init('tabsroom', editors=2)

PARTNER_LAMP = (
    'entity\n{\n\t"id" "50"\n\t"classname" "light"\n\t"targetname" "partner_lamp"\n'
    '\t"origin" "300 300 64"\n\t"_light" "255 220 150 200"\n}\n'
)
OWN_LAMP = (
    'entity\n{\n\t"id" "60"\n\t"classname" "light"\n\t"targetname" "own_lamp"\n'
    '\t"origin" "32 32 80"\n\t"_light" "180 220 255 200"\n}\n'
)
C.write_map(
    [C.box(-1024, -1024, -16, 1024, 1024, 0, C.WALL, 2), C.box(0, 0, 0, 64, 64, 64, C.WALL, 20)],
    PARTNER_LAMP,
)
OWN = f'{C.W}/maps/own/own.vmf'
os.makedirs(os.path.dirname(OWN))
open(OWN, 'w', newline='\r\n').write(
    'versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
    'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n'
    + C.box(-1024, -1024, -16, 1024, 1024, 0, C.WALL, 2)
    + C.box(0, 0, 0, 64, 64, 64, C.WALL, 30)
    + '}\n'
    + OWN_LAMP
)
CLIP = f'{C.W}/clipboard.txt'


def sha(path):
    return hashlib.sha256(open(path, 'rb').read()).hexdigest()


def same_path(a, b):
    return bool(a) and bool(b) and os.path.normcase(os.path.abspath(a)) == os.path.normcase(os.path.abspath(b))


def tab_of(e, path):
    for i, t in enumerate(e.call(cmd='tabs', op='state')['tabs']):
        if same_path(t['path'], path):
            return i
    return None


def wait_map(e, path, timeout=120):
    return C.until(
        f'{e.who} on {os.path.basename(path)}',
        lambda: (lambda s: s if s.get('loaded') and same_path(s.get('file'), path) else None)(e.call(cmd='status')),
        timeout,
    )


def entities(e):
    return e.call(cmd='list', limit=200)['entities']


def ent_by_name(e, name):
    return [x for x in entities(e) if (x.get('targetname') or '').lower() == name.lower()]


def solid_ids(e, tag):
    p = f'{C.W}/{e.who}_{tag}.vmf'
    e.collab('save_copy', path=p)
    return C.vmf_solid_ids(p)


def brush_count(e, tag):
    return len(solid_ids(e, tag))


def hover_view_center(e):
    v = (e.call(cmd='ui') or {}).get('view_rect')
    if not v:
        raise RuntimeError('no view_rect')
    e.inp({'move': [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]}, {'wait': 4}, frames=4)


own_sha0 = sha(OWN)
scale = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
srv = C.Server()
a = b = None
try:
    a = C.Ed('a', scale=scale)
    b = C.Ed('b', scale=1.0)
    C.until('a up', lambda: a.call(cmd='app', op='state') is not None, 120)
    a.call(cmd='app', op='dialog_result', kind='open', path=OWN)
    C.check(bool(wait_map(a, OWN)), 'own local map opened')

    s = a.join('A', srv.port)
    sb = b.join('B', srv.port)
    C.check(bool(sb), 'partner B joined the room')
    room_map = a.call(cmd='status').get('file')
    C.check(bool(s) and same_path(room_map, s['cache']) and not same_path(room_map, OWN), f'in the room on its map ({room_map})')

    i_own = tab_of(a, OWN)
    j_room = tab_of(a, room_map)
    C.check(i_own is not None and j_room is not None, f'both local and online tabs coexist ({a.call(cmd="tabs", op="state")["tabs"]})')
    a.shot('in_room')
    tstate = a.call(cmd='tabs', op='state')['tabs']
    mname = os.path.splitext(os.path.basename(C.MAP))[0]
    C.check(tstate[j_room]['title'] == f'Комната: {mname}', f'online tab title ({tstate[j_room]["title"]!r})')
    C.check(tstate[j_room]['online'] is True and tstate[j_room]['online_phase'] == 'live' and tstate[j_room]['online_away'] is False, f'online tab metadata ({tstate[j_room]})')
    r = a.rect(f'tab:{j_room}')
    C.check(bool(r) and r[2] - r[0] >= 100, f'the room\'s tab is wide enough to read ({r})')

    # Distinct Online camera + independent Online edit (undo depth = 1)
    a.call(cmd='camera', pos=[160, -320, 260], ang=[30, 90])
    a.settle(4)
    cam_online = a.call(cmd='camera')['pos']
    a_lamp = a.call(cmd='place', **{'class': 'light', 'pos': [-500, -500, 64], 'kv': {'targetname': 'a_online_lamp'}})['id']
    C.check(bool(C.same(a, b)), 'initial Online edit synced to partner')
    online_undo0 = a.call(cmd='status')['undo']
    C.check(online_undo0 == 1, f'Online undo has 1 step ({online_undo0})')

    # 1) Switch from Online to Local via real Ctrl+Tab shortcut
    a.ctrl('Tab', frames=12)
    C.check(bool(wait_map(a, OWN)), 'Ctrl+Tab switched from Online to local map')
    a.shot('on_local_while_away')
    st_away = a.st()
    C.check(st_away['away'] is True and st_away['phase'] == 'live', f'Online link stays parked & live while away ({st_away["phase"]}, away={st_away["away"]})')
    C.check(a.call(cmd='status')['undo'] == 0, f'local map has its own clean undo ({a.call(cmd="status")["undo"]})')
    tstate_away = a.call(cmd='tabs', op='state')['tabs']
    C.check(tstate_away[tab_of(a, room_map)]['online_away'] is True, f'tab strip reports online_away ({tstate_away})')

    # 2) While A is on the local map, remote partner B edits the Online map
    b.call(cmd='move', ids=[50], to=[420, 360, 96])
    b_added = b.call(cmd='place', **{'class': 'light', 'pos': [-220, 220, 64], 'kv': {'targetname': 'from_partner'}})['id']
    C.check(bool(b.quiet(10)), 'partner B edits accepted by server')
    time.sleep(0.5)
    a.settle(4)
    C.check(not ent_by_name(a, 'from_partner') and not ent_by_name(a, 'partner_lamp'), 'partner edits never leak into local map while away')
    C.check(a.st()['unconfirmed'] == 0, 'no stray unconfirmed ops while away')

    # 3) Copy on local map: verify real Ctrl+C shortcut writes isolated clipboard, then copy block+prop construction together
    a.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=6)
    a.call(cmd='brush', op='select', ids=[30])
    a.settle(4)
    a.ctrl('c', frames=10)
    clip_txt = open(CLIP, encoding='utf-8').read() if os.path.exists(CLIP) else ''
    C.check(clip_txt.startswith('RUSTYHAMMER-CLIP 1'), f'Ctrl+C wrote isolated clipboard ({len(clip_txt)} chars)')
    cp = a.call(cmd='copy', ids=[60], brushes=[30])
    C.check(cp['things'] == 1 and cp['blocks'] == 1, f'copied block+prop construction together ({cp})')
    C.check(sha(OWN) == own_sha0, 'local map file unchanged on disk after copy')

    # 4) Return to Online via real Ctrl+Tab shortcut and verify camera, undo, and partner's edits arrived while away
    a.ctrl('Tab', frames=12)
    C.check(bool(wait_map(a, room_map)), 'Ctrl+Tab returned to Online map')
    a.shot('returned_online')
    st_back = a.st()
    C.check(st_back['away'] is False and st_back['phase'] == 'live', f'Online session active & live on return ({st_back["phase"]}, away={st_back["away"]})')
    cam_back = a.call(cmd='camera')['pos']
    C.check(all(abs(cam_back[k] - cam_online[k]) < 2.0 for k in range(3)), f'Online camera restored ({cam_back} vs {cam_online})')
    C.check(a.call(cmd='status')['undo'] == online_undo0, f'Online undo preserved ({a.call(cmd="status")["undo"]})')
    C.check(bool(C.until('partner edits visible on A', lambda: ent_by_name(a, 'from_partner'), 15)), 'partner\'s new entity from while away appeared on return')
    pl = ent_by_name(a, 'partner_lamp')
    C.check(bool(pl) and all(abs(pl[0]['origin'][k] - [420, 360, 96][k]) < 1.0 for k in range(3)), f'partner\'s move from while away applied ({pl})')
    C.check(bool(C.same(a, b)), 'A and B converged after A returned')

    # 5) Paste local block+prop construction into Online via real Ctrl+V shortcut onto open ground
    solids_before = solid_ids(a, 'before_paste')
    brushes_before = len(solids_before)
    flat_ids_before = {x['id'] for x in entities(a)} | {i for grp in solids_before for i in grp}
    a.call(cmd='camera', pos=[-300, -520, 280], ang=[48, 90])
    a.settle(6)
    hover_view_center(a)
    a.ctrl('v', frames=16)
    pasted_lamps = C.until('pasted prop in Online', lambda: ent_by_name(a, 'own_lamp'), 15)
    C.check(bool(pasted_lamps), f'Ctrl+V pasted local prop into Online ({pasted_lamps})')
    solids_after = solid_ids(a, 'after_paste')
    C.check(len(solids_after) == brushes_before + 1, f'Ctrl+V pasted local world block into Online ({len(solids_after)} vs {brushes_before})')
    # solid and side ids are separate counters in VMF, so the room map itself may reuse a number across
    # them (box 2's side 20 next to solid 20); only what the paste brought in must be new
    pasted_nums = [i for grp in solids_after if grp not in solids_before for i in grp]
    C.check(bool(pasted_nums) and len(pasted_nums) == len(set(pasted_nums)) and not set(pasted_nums) & flat_ids_before,
            f'pasted block got fresh solid/side IDs ({pasted_nums})')
    if pasted_lamps:
        pid = pasted_lamps[0]['id']
        C.check(pid not in flat_ids_before and pid != 60, f'pasted prop got fresh non-colliding ID ({pid})')
        C.check(abs(pasted_lamps[0]['origin'][2] - 80.0) < 2.0, f'pasted prop kept relative height above pasted block ({pasted_lamps[0]["origin"]})')
    C.check(bool(C.same(a, b)), 'pasted block+prop replicated to partner B')
    C.check(bool(ent_by_name(b, 'own_lamp')) and brush_count(b, 'b_after_paste') == brushes_before + 1, 'partner B sees both pasted block and pasted prop')
    a.shot('pasted_in_online')

    # Single Ctrl+Z removes BOTH pasted block and pasted prop in Online, leaving prior Online step intact
    a.ctrl('z', frames=14)
    C.check(bool(C.until('one undo cleared pasted prop', lambda: not ent_by_name(a, 'own_lamp'), 15)), 'one Ctrl+Z removed pasted prop')
    C.check(brush_count(a, 'after_undo') == brushes_before, f'same single Ctrl+Z removed pasted block ({brush_count(a, "after_undo2")} vs {brushes_before})')
    C.check(a.call(cmd='status')['undo'] == online_undo0, f'earlier Online undo step still intact ({a.call(cmd="status")["undo"]})')
    C.check(bool(C.same(a, b)), 'undo of paste replicated cleanly to partner B')

    # 6) Copy from Online to Local via real Ctrl+C -> tab click -> Ctrl+V, confirm Online untouched by local edit
    partner_ent = ent_by_name(a, 'from_partner')[0]['id']

    def b_holds():
        return any(partner_ent in v for v in a.st()['held_by_others'].values())

    # B still has its new lamp selected: A cannot take it, yet copying it changes nothing of B's
    C.check(bool(C.until('B holds its lamp', b_holds, 15)), 'partner B still holds the entity it placed')
    b_digest_held = b.digest()
    a.call(cmd='select', ids=[partner_ent])
    C.check(bool(C.until('held lamp left A\'s selection', lambda: not [x for x in entities(a) if x.get('selected')], 15)),
            'what B holds left A\'s selection')
    a.ctrl('c', frames=10)
    clip_txt = open(CLIP, encoding='utf-8').read() if os.path.exists(CLIP) else ''
    C.check('from_partner' in clip_txt and 'own_lamp' not in clip_txt, 'Ctrl+C in Online copied the entity B still holds')
    a.shot('copied_held')
    time.sleep(0.5)
    C.check(b_holds() and b.digest() == b_digest_held and a.st()['unconfirmed'] == 0, 'copying what B holds sent nothing and B still holds it')

    # and once B lets it go, A selects it like any other
    b.call(cmd='select', ids=[])
    C.check(bool(C.until('B let go of its lamp', lambda: partner_ent not in b.st()['my_holds'] and not any(partner_ent in v for v in a.st()['held_by_others'].values()), 15)),
            'partner B released the entity it placed')
    a.call(cmd='select', ids=[partner_ent])
    a.settle(4)
    a.ctrl('c', frames=10)
    clip_txt = open(CLIP, encoding='utf-8').read() if os.path.exists(CLIP) else ''
    C.check('from_partner' in clip_txt and 'own_lamp' not in clip_txt, 'Ctrl+C in Online put the partner\'s entity into the clipboard')
    b_digest_before_local = b.digest()
    i_own = tab_of(a, OWN)
    a.click(f'tab:{i_own}', frames=12)
    C.check(bool(wait_map(a, OWN)), 'clicked local tab from Online')
    C.check(sha(OWN) == own_sha0, 'local map file still untouched before paste')
    a.call(cmd='camera', pos=[-300, -520, 280], ang=[48, 90])
    a.settle(6)
    hover_view_center(a)
    a.ctrl('v', frames=16)
    C.check(bool(C.until('Online entity pasted into local map', lambda: ent_by_name(a, 'from_partner'), 15)), 'Ctrl+V pasted Online entity into local map')
    a.shot('pasted_in_local')
    time.sleep(0.5)
    C.check(b.digest() == b_digest_before_local and a.st()['unconfirmed'] == 0, 'local paste never sent anything to Online')
    a.ctrl('z', frames=12)
    C.check(bool(C.until('local undo removed paste', lambda: not ent_by_name(a, 'from_partner'), 15)), 'local Ctrl+Z undid local paste')
    C.check(sha(OWN) == own_sha0, 'local map file never overwritten on disk')

    # 7) Closing Online tab asks explicit confirmation; Cancel keeps session; Leave ends Online and keeps local map
    j_room = tab_of(a, room_map)
    a.click(f'tab_close:{j_room}', frames=10)
    C.check(bool(C.until('explicit leave dialog on Online tab close', lambda: (a.st().get('room') or {}).get('dialog') == 'leave', 15)), 'closing Online tab opens Leave confirmation')
    a.shot('close_online_tab_ask')
    a.click('together:leave:cancel', frames=8)
    C.check(a.st()['phase'] == 'live' and a.st()['away'] is True, 'cancelling leave dialog keeps Online session alive')

    a.click('menu:Онлайн', frames=8)
    a.click('together:leave', frames=8)
    a.shot('leave_question')
    a.click('together:leave:plain', frames=10)
    C.check(bool(C.until('out of the room', lambda: str(a.st()['phase']).lower() == 'off', 30)), f'out of the room ({a.st()["phase"]})')
    a.shot('left')
    C.check(same_path(a.call(cmd='status').get('file'), OWN), 'local map stays open after leaving parked Online session')
    C.check(tab_of(a, room_map) is None and tab_of(a, OWN) is not None, 'Online tab removed after explicit Leave, local tab kept')
    C.check(sha(OWN) == own_sha0, 'local map file byte-for-byte unchanged end-to-end')
except Exception as ex:
    C.check(False, f'run broke: {ex!r}')
finally:
    if b:
        b.kill()
    if a:
        a.kill()
    srv.stop()
C.finish('tabsroom')
