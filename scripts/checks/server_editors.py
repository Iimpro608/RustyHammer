"""The standing server with two real editors (started through ownport.py) and a headless owner on the side:
the editor trusts the server's fingerprint, logs in with an invitation, both editors' lamps reach the other and the
saved file, the journal names who put each down, a viewer's lamp goes nowhere, a kick sends the editor away, a hard
kill of the server mid-edit loses nothing and both editors come back.

    python -I scripts/checks/server_editors.py      (WF_COLLAB_EXE: the editor, RH_SERVER_EXE: the server)
"""
import os, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, check, same, until  # noqa: E402
import srvlib as S  # noqa: E402
from assetslib import box, WALL  # noqa: E402

L.CONTROL = range(42180, 42200)
PW = {'a': 'хозяйка-пароль', 'b': 'петин-пароль', 'adm': 'админ-пароль'}


def lamps(ed):
    return {e['id']: [round(v, 1) for v in e['origin']] for e in ed.call(cmd='list', **{'class': 'light'})['entities']}


def view_mid(ed):
    v = ed.call(cmd='ui')['view_rect']
    return [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]


def place_lamp(ed):
    ed.key('Escape')
    ed.inp({'key_down': 'Alt'}, {'key': '1'}, {'key_up': 'Alt'}, frames=8)
    ed.call(cmd='tool', name='select')
    ed.settle(4)
    b0 = set(lamps(ed))
    m = view_mid(ed)
    ed.key('L')
    ed.inp({'move': [m[0], m[1] + 40]}, {'wait': 3}, {'click': 'left'}, {'wait': 3}, frames=6)
    ed.key('Escape')
    new = until(f'a lamp in {ed.who}', lambda: set(lamps(ed)) - b0, 10)
    ed.call(cmd='tool', name='select')
    ed.settle(4)
    return min(new) if new else None


def cli(f, *words):
    r = subprocess.run([f.exe, *words], capture_output=True, timeout=30)
    return r.stdout.decode('utf-8', 'replace')


def code_of(text):
    return text.split('):', 1)[1].split()[0] if '):' in text else ''


def connect(ed, f, user, password, invite=None):
    until(f'{ed.who} up', lambda: ed.call(cmd='app', op='state') is not None, 120)
    ed.collab('server', addr=f'127.0.0.1:{f.port}', user=user, password=password, invite=invite)
    st = until(f'{ed.who} asks to trust', lambda: (lambda s: s['phase'] in ('trust', 'live') and s)(ed.st()), 60)
    return st


def live(ed):
    s = until(f'{ed.who} live', lambda: (lambda s: s['phase'] == 'live' and s)(ed.st()), 120)
    until(f'{ed.who} scene', lambda: ed.call(cmd='status').get('loaded'), 120)
    return s


L.init('srv_eds')
t = 16
solids = [box(-t, -t, -t, 512 + t, 512 + t, 0, WALL, 2), box(-t, -t, 0, 0, 512 + t, 256, WALL, 4), box(512, -t, 0, 512 + t, 512 + t, 256, WALL, 5),
          box(0, -t, 0, 512, 0, 256, WALL, 6), box(0, 512, 0, 512, 512 + t, 256, WALL, 7)]
text = ('versioninfo\n{\n\t"editorversion" "400"\n\t"editorbuild" "8864"\n\t"mapversion" "1"\n\t"formatversion" "100"\n\t"prefab" "0"\n}\n'
        'world\n{\n\t"id" "1"\n\t"mapversion" "1"\n\t"classname" "worldspawn"\n\t"skyname" "sky_day01_01"\n' + ''.join(solids) + '}\n'
        'entity\n{\n\t"id" "100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "256 256 8"\n}\n')
S.SB = L.W
F = S.Folder('server', text, map_name='dvor', autosave=600)
F.start()
owner_code = F.owner_code()
ed_code = code_of(cli(F, 'invite', 'editor'))
adm_code = code_of(cli(F, 'invite', 'owner'))
check(owner_code and ed_code and adm_code, 'owner, editor and second owner invitations')
adm = S.Client(F.port, 'Админ', PW['adm'], invite=adm_code)
check(adm.welcome is not None, 'headless second owner logs in')

A = Ed('a')
B = Ed('b')
try:
    st = connect(A, F, 'Хозяйка', PW['a'], owner_code)
    check(st and st['phase'] == 'trust' and F.fingerprint()[:8].lower() in str(st.get('trust', '')).replace(' ', '').lower(),
          f'first connect: A is asked to trust the fingerprint the server printed ({st and st.get("trust")})')
    A.shot('1_trust')
    A.collab('trust', yes=True)
    sa = live(A)
    check(sa and sa.get('role') == 'owner', f'A is in as the owner ({sa and sa.get("role")})')
    connect(B, F, 'Петя', PW['b'], ed_code)
    B.collab('trust', yes=True)
    sb = live(B)
    check(sb and sb.get('role') == 'editor', f'B is in as an editor ({sb and sb.get("role")})')

    la = place_lamp(A)
    check(la and until('A lamp in B', lambda: la in lamps(B), 15), f'A puts a lamp down, B has it ({la})')
    lb = place_lamp(B)
    check(lb and until('B lamp in A', lambda: lb in lamps(A), 15), f'B puts a lamp down, A has it ({lb})')
    check(same(A, B, timeout=20), 'both hold the same map')
    A.shot('2_both_lamps')
    B.shot('2_both_lamps')
    j = adm.journal(limit=10)
    who = {th['key']['v']: e['user'] for e in (j['entries'] if j else []) for th in e['things']}
    check(who.get(la) == 'Хозяйка' and who.get(lb) == 'Петя', f'the journal names who put each lamp down ({who})')

    r = adm.admin({'a': 'set_role', 'user': 'Петя', 'role': 'viewer'})
    check(r and r['ok'] and until('B is a viewer', lambda: B.st().get('role') == 'viewer', 10), 'made a viewer, B knows it at once')
    before = set(lamps(A))
    place_lamp(B)
    time.sleep(3)
    check(set(lamps(A)) == before, f'a viewer\'s lamp reaches no one (A has {len(lamps(A))}, before {len(before)})')
    check(until('B takes it back', lambda: set(lamps(B)) <= before, 10), f'the viewer\'s own editor does not keep the refused lamp (B has {len(lamps(B))})')
    B.shot('3_viewer')
    adm.admin({'a': 'set_role', 'user': 'Петя', 'role': 'editor'})
    until('B editor again', lambda: B.st().get('role') == 'editor', 10)

    # hard kill in the middle of edits
    lb2 = place_lamp(B)
    la2 = place_lamp(A)
    A.quiet(10)
    B.quiet(10)
    F.kill()
    F.start()
    check(until('A back', lambda: A.st()['phase'] == 'live', 90) and until('B back', lambda: B.st()['phase'] == 'live', 90), 'after a hard kill both editors come back by themselves')
    check(until('lamps after restart', lambda: {la, lb, la2, lb2} <= set(lamps(A)) and {la, lb, la2, lb2} <= set(lamps(B)), 30), 'no accepted lamp lost by the kill')
    check(same(A, B, timeout=20), 'both hold the same map after the restart')
    adm = S.Client(F.port, 'Админ', PW['adm'])

    r = adm.admin({'a': 'kick', 'user': 'Петя'})
    check(r and r['ok'] and until('B sent away', lambda: B.st()['phase'] not in ('live',), 15), f'kick: B is sent away ({B.st()["phase"]})')
    time.sleep(5)
    check(B.st()['phase'] != 'live', 'a kicked editor does not come back by itself')
    B.shot('4_kicked')

    adm.close()
    code = F.stop()
    saved = F.saved_text()
    check(code == 0 and all(f'"id" "{i}"' in saved for i in (la, lb, la2, lb2)), 'the server saves on stop: all four lamps are in its file')
finally:
    for e in (A, B):
        e.kill()
    if F.proc and F.proc.poll() is None:
        F.kill()

L.finish('server_editors')
