"""The windows of a standing server, by real clicks and typing, with two editors and a local rh-server.

A (the first owner) starts at the start screen: «Подключиться к серверу…», «У меня код приглашения», name,
code, password twice; the fingerprint window shows the server's own fingerprint and «Доверять» lets her in as
Хозяин. B comes with an editor invitation the same way, then leaves and comes back: a wrong password is said
plainly and keeps the window, the right one goes in without asking about the fingerprint again. A's change
reaches B, B's journal names A and a click on the thing there selects it in B. A makes an invitation in «Люди
сервера» (the code is shown, never in the status), makes B a viewer (B sees it and his change goes nowhere),
kicks B (B is told). The server is restarted: A comes back by herself. The server gets a new certificate: A
stops trying and says the fingerprint changed. Every window is looked at for cut or overlapping text.

    python -I scripts/checks/server_ui.py [scale]     (WF_COLLAB_EXE: the editor, RH_SERVER_EXE: the server)
"""
import os, subprocess, sys, time, shutil

SCALE = sys.argv[1] if len(sys.argv) > 1 else '1.0'
# Without it the editor opens 1600x900 logical at any scale: 1.5 would be checked on a 2400x1350 window.
os.environ.setdefault('WF_WINDOW', '1280x800')
os.environ['WF_WINDOW'] = '1280x800'
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, check, until  # noqa: E402
import srvlib as S  # noqa: E402

L.CONTROL = range(42260, 42280)
TAG = 'srvui_' + SCALE.replace('.', '')
PW_A, PW_B = 'аня-пароль-1', 'боря-пароль-2'


def press(ed, name):
    try:
        ed.click(name)
    except RuntimeError:
        rects = (ed.call(cmd='ui') or {}).get('rects') or {}
        print('     marks now:', sorted(k for k in rects if k.split(':')[0] in ('together', 'admin', 'journal')))
        raise


def reach(ed, name, *over):
    """Scrolls the list under the mark over with the wheel, as a hand does, until 
ame shows."""
    for _ in range(10):
        # marks are clipped to the list: a sliver at its bottom edge is not yet a button a hand can press
        m = ed.rect(name)
        if m and m[3] - m[1] >= 18 * float(SCALE):
            return
        r = next((x for x in map(ed.rect, over) if x), None)
        if not r:
            return
        ed.inp({'move': [(r[0] + r[2]) / 2, (r[1] + r[3]) / 2]}, {'wait': 2}, {'wheel': -2}, {'wait': 4}, frames=4)


def typed(ed, field, text):
    press(ed, field)
    ed.inp({'key_down': 'Control'}, {'key': 'a'}, {'key_up': 'Control'}, {'key': 'Backspace'}, {'text': text}, frames=4)


def room(ed):
    return ed.st().get('room') or {}


BASE_CUT = {'Расставить'}


def in_keys_panel(ed, c):
    """A cut text starts inside the key-hint panel (it runs out of it, so only its corner is inside). Marks come
    in window pixels, the text audit in interface points."""
    p = [v / float(SCALE) for v in ed.rect('keys:panel') or []]
    r = c.get('rect')
    return bool(p and r) and p[0] - 1 <= r[0] <= p[2] and p[1] - 1 <= r[1] <= p[3]


def fit(ed, where):
    ed.settle(4)
    time.sleep(0.2)
    t = ed.call(cmd='ui').get('texts') or {}
    cut, over = t.get('cut') or [], t.get('overlap') or []
    # Cut at 1.25 / 1.5 in 1280x800 on the base branch too (key-hint panel, the selection bar's «Расставить»):
    # said, not failed here, so this check stays about the server windows.
    base = [c for c in cut if c['text'] in BASE_CUT or in_keys_panel(ed, c)]
    cut = [c for c in cut if c not in base]
    if cut:
        print(f'     cut at {where}: keys:panel {ed.rect("keys:panel")} {[(c["text"], c.get("rect"), c.get("box")) for c in cut][:4]}')
    if base:
        print(f'     base cut at {where}: {[c["text"] for c in base][:4]}')
    ed.shot(where)
    return check(not cut and not over, f'{ed.who} {where}: none cut, none over another {[c["text"] for c in cut][:4]} {[(o["a"], o["b"]) for o in over][:3]}')


def heights(ed, marks):
    return {m: (lambda r: r and r[3] - r[1])(ed.rect(m)) for m in marks}


def whole(ed, full, where):
    """Each mark is on screen at the height it has when whole (full: mark -> height). Marks are clipped to
    their window, so a widget half under the scroll edge comes back shorter and one scrolled away not at all."""
    now = heights(ed, full)
    bad = [m for m in full if not full[m] or not now[m] or now[m] < full[m] - 1.0]
    return check(not bad, f'{ed.who} {where}: whole without scrolling {now} (whole: {full})')


def cli(f, *words):
    return subprocess.run([f.exe, '--folder', f.dir, *words], capture_output=True, timeout=60).stdout.decode('utf-8', 'replace')


def code_of(text):
    return text.split('):', 1)[1].split()[0] if '):' in text else ''


def phase(ed):
    return ed.st()['phase']


def server_window(ed, user, password, invite=None):
    """From wherever the editor is: the server window, filled and sent."""
    until('start screen or menu', lambda: ed.rect('start:server') or ed.rect('menu:Онлайн'), 60)
    if ed.rect('start:server'):
        ed.click('start:server')
    else:
        ed.click('menu:Онлайн')
        ed.click('together:server')
    until('server window', lambda: room(ed).get('dialog') == 'server', 10)
    typed(ed, 'together:srv:addr', f'127.0.0.1:{F.port}')
    typed(ed, 'together:srv:user', user)
    on = bool(ed.rect('together:srv:invite'))
    if bool(invite) != on:
        ed.click('together:srv:invite_on')
    if invite:
        typed(ed, 'together:srv:invite', invite)
    typed(ed, 'together:srv:pass', password)
    if invite:
        typed(ed, 'together:srv:pass2', password)


def live(ed, timeout=120):
    s = until(f'{ed.who} live', lambda: (lambda s: s['phase'] == 'live' and s)(ed.st()), timeout)
    until(f'{ed.who} scene', lambda: ed.call(cmd='status').get('loaded'), 120)
    return s


def lamps(ed):
    return {e['id']: e['origin'] for e in ed.call(cmd='list', **{'class': 'light'})['entities']}


L.init(TAG)
S.SB = L.W
text = ('versioninfo\n{\n\t"editorversion" "400"\n\t"mapversion" "1"\n}\n'
        'world\n{\n\t"id" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + L.box(-512, -512, -16, 512, 512, 0, L.WALL, 2) + '}\n'
        'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "0 0 8"\n}\n'
        'entity\n{\n\t"id" "101"\n\t"classname" "light"\n\t"_light" "255 240 220 400"\n\t"origin" "-200 0 96"\n}\n')
F = S.Folder('server', text, map_name='dvor', autosave=600)
F.start()
owner_code = F.owner_code()
fp = F.fingerprint()
check(bool(owner_code) and len(fp) == 64, 'the server made the first owner invitation and its fingerprint')
A = B = None
try:
    # ------------------------------------------------------------ A: invitation, fingerprint, in as owner
    A = Ed('a', scale=float(SCALE))
    until('A up', lambda: A.call(cmd='app', op='state') is not None, 120)
    check(bool(until('start button', lambda: A.rect('start:server'), 30)), 'the start screen has «Подключиться к серверу…»')
    fit(A, '0_start')
    server_window(A, 'Аня', PW_A, owner_code)
    fit(A, '1_server_window_invite')
    A.click('together:srv:go')
    s = until('A asked to trust', lambda: (lambda s: s['phase'] == 'trust' and s)(A.st()), 30)
    check(bool(s) and (s.get('trust') or {}).get('fingerprint', '').replace(' ', '').lower() == fp, f'the fingerprint shown is the server\'s own: {s and s.get("trust")}')
    check(room(A).get('dialog') == 'trust', 'the fingerprint window is up')
    fit(A, '2_trust_new')
    A.click('together:trust:yes')
    s = live(A)
    check(bool(s) and s.get('role') == 'owner', f'A is in as Хозяин: {s and s.get("role")}')
    tab = until('the server\'s map on a tab', lambda: next((t for t in A.call(cmd='tabs', op='state')['tabs'] if t['active']), None), 60) or {}
    # the tab goes by the server's name; the map's file name is only in the hover
    check(tab.get('title') == 'Проверка', f'the server\'s map tab is called by the server\'s name ({tab.get("title")!r})')
    A.shot(f'{TAG}_tab')
    saved = A.call(cmd='settings').get('servers') if isinstance(A.call(cmd='settings'), dict) else None
    st = A.st()
    check(any(x.get('addr', '').endswith(str(F.port)) for x in st.get('saved_servers') or st.get('servers') or []), 'the server is remembered')
    check('password' not in str(st).lower() or PW_A not in str(st), 'the password is not in the status')
    A.click('menu:Онлайн')
    fit(A, '3_menu_owner')
    A.key('Escape')
    A.click('menu:Онлайн')
    A.click('together:people')
    fit(A, '4_people_owner')

    # ------------------------------------------------------------ B: editor invitation from the console
    ed_code = code_of(cli(F, 'invite', 'editor'))
    check(bool(ed_code), 'an editor invitation from the server console')
    B = Ed('b', scale=float(SCALE))
    until('B up', lambda: B.call(cmd='app', op='state') is not None, 120)
    server_window(B, 'Боря', PW_B, ed_code)
    B.click('together:srv:go')
    until('B asked to trust', lambda: phase(B) == 'trust', 30)
    B.click('together:trust:yes')
    s = live(B)
    check(bool(s) and s.get('role') == 'editor', f'B is in as Редактор: {s and s.get("role")}')
    check(until('A sees B', lambda: [p for p in A.st()['peers'] if p['name'] == 'Боря'], 20) is not None, 'A sees Боря')

    # ------------------------------------------------------------ B leaves, wrong password, right password
    B.click('menu:Онлайн')
    B.click('together:leave')
    B.click('together:leave:plain')
    until('B off', lambda: phase(B) in ('off', 'refused'), 20)
    server_window(B, 'Боря', 'неверный-пароль')
    B.settle(4)
    login = heights(B, ['together:srv:user', 'together:srv:pass', 'together:srv:go'])
    B.click('together:srv:go')
    r = until('wrong password', lambda: (lambda s: s['phase'] == 'refused' and s['refusal'])(B.st()), 30)
    check(bool(r) and 'пароль' in r.lower(), f'a wrong password, said plainly: {r}')
    check(room(B).get('dialog') == 'server', 'the window stays for another try')
    fit(B, '5_wrong_password')
    whole(B, login, '5_wrong_password: name, password, «Подключиться»')
    typed(B, 'together:srv:pass', PW_B)
    B.click('together:srv:go')
    s = until('B back without the trust question', lambda: (lambda s: s['phase'] in ('live', 'trust') and s)(B.st()), 60)
    check(bool(s) and s['phase'] == 'live', f'the remembered fingerprint is not asked again: {s and s["phase"]}')
    live(B)

    # ------------------------------------------------------------ A changes a lamp; B's journal names A and selects it
    A.call(cmd='select', ids=[101])
    A.call(cmd='move', ids=[101], to=[-136, 0, 96])
    A.call(cmd='select', ids=[])
    moved = until('B sees the lamp moved', lambda: (lambda o: o and abs(o[0] - (-136)) < 0.5 and o)(lamps(B).get(101)), 20)
    check(bool(moved), f'A\'s move shows in B: {lamps(B).get(101)}')
    B.click('menu:Онлайн')
    B.click('together:journal')
    rows = until('journal rows', lambda: (B.st().get('journal') or {}).get('entries'), 20) or []
    check(bool(rows) and rows[0].get('user') == 'Аня', f'the newest line names Аня: {rows[:1]}')
    fit(B, '6_journal')
    if check(bool(until('thing chip', lambda: B.rect('journal:thing:0:0'), 10)), 'the line has the thing to click'):
        B.click('journal:thing:0:0')
        sel = until('B selected it', lambda: B.call(cmd='list', expr='id=101', limit=1)['entities'][0]['selected'], 10)
        check(bool(sel), 'a click in the journal selects the lamp in B')

    # ------------------------------------------------------------ A: «Люди сервера»: invitation, viewer, kick
    A.click('menu:Онлайн')
    A.click('together:admin')
    until('people list', lambda: (A.st().get('people') or {}).get('users'), 20)
    fit(A, '7_admin')
    A.click('admin:invite:go')
    shown = until('invite shown', lambda: (A.st().get('srvwin') or {}).get('invite_shown'), 20)
    check(bool(shown), 'the new invitation code is shown in the window')
    check(not any(len(w) == 12 and w.isupper() for w in str(A.st()).replace('"', ' ').replace("'", ' ').split()), 'the code is not in the status')
    fit(A, '8_invite_code')
    A.click('admin:invite:done')
    until('people list back', lambda: A.rect('admin:role:0'), 10)
    A.settle(4)
    names = [u['name'] for u in (A.st().get('people') or {}).get('users') or []]
    if check('Аня' in names and 'Боря' in names, f'both are in the list after «Готово»: {names}'):
        a, b = names.index('Аня'), names.index('Боря')
        # Аня's own row is the measure of a whole row: same widgets, only disabled.
        row = heights(A, [f'admin:role:{a}', f'admin:revert:{a}'])
        # At 1.5 in 1280x800 the list is left about 250 px, less than two rows of three lines each: there the
        # second row is only asked to be reachable, which reach() below does by the wheel.
        if float(SCALE) <= 1.25:
            whole(A, {f'admin:role:{b}': row[f'admin:role:{a}'], f'admin:revert:{b}': row[f'admin:revert:{a}']},
                  '8b_after_done: Боря\'s row')
    reach(A, 'admin:role:1', 'admin:role:0')
    fit(A, '8b_after_done')
    users = (A.st().get('people') or {}).get('users') or []
    k = next((i for i, u in enumerate(users) if u['name'] == 'Боря'), None)
    check(k is not None, f'Боря is in the list: {[u["name"] for u in users]}')
    press(A, f'admin:role:{k}')
    A.click(f'admin:role:{k}:viewer')
    v = until('B is a viewer', lambda: B.st().get('role') == 'viewer', 20)
    check(bool(v), 'B sees his role is now Зритель')
    B.click('menu:Онлайн')
    B.click('together:people')
    fit(B, '9_viewer_people')
    before = lamps(A).get(101)
    B.call(cmd='select', ids=[101])
    B.try_call(cmd='move', ids=[101], to=[-136, 64, 96])
    time.sleep(2)
    check(lamps(A).get(101) == before, 'a viewer\'s change does not reach the others')
    check(lamps(B).get(101) == before, 'a viewer\'s map stays as the server has it')
    B.shot('10_viewer_refused')
    users = (A.st().get('people') or {}).get('users') or []
    k = next((i for i, u in enumerate(users) if u['name'] == 'Боря'), None)
    reach(A, f'admin:kick:{k}', 'admin:role:0', 'admin:role:1')
    A.click(f'admin:kick:{k}')
    r = until('B kicked', lambda: (lambda s: s['phase'] == 'refused' and s['refusal'])(B.st()), 20)
    check(bool(r), f'B is told he was sent away: {r}')
    fit(B, '11_kicked')

    # ------------------------------------------------------------ server restart: A comes back by herself
    check(F.stop() == 0, 'the server saves and stops')
    until('A lost', lambda: phase(A) == 'lost', 30)
    F.start()
    s = until('A back', lambda: phase(A) == 'live', 90)
    check(bool(s), 'A comes back by herself after the server restart')

    # ------------------------------------------------------------ new certificate: A stops and says so
    F.stop()
    shutil.rmtree(F.dir + '/data/tls', ignore_errors=True)
    F.start()
    check(F.fingerprint() != fp, 'the server has a new certificate')
    r = until('A refuses the new fingerprint', lambda: (lambda s: s['phase'] == 'refused' and s['refusal'])(A.st()), 90)
    check(bool(r) and 'отпечат' in r.lower(), f'a changed fingerprint is said plainly and A stops trying: {r}')
    fit(A, '12_fingerprint_changed')
finally:
    for e in (A, B):
        if e:
            e.kill()
    try:
        F.stop()
    except Exception:  # noqa: BLE001
        F.kill()
L.finish(TAG)
