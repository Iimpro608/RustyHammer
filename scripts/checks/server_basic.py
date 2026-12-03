"""The standing server with headless clients, no editor: first owner, invitations, roles on every message,
wrong passwords and their limit, kick / block / role change / password reset / taking back a person's changes,
the journal naming the right person, TLS only (a plain client gets nothing readable), a hard kill in the middle
of edits losing no accepted change, a clean stop saving the map, a server with no map taking one from its owner.

    python server_basic.py         (RH_SERVER_EXE=<rh-server.exe> to test another build)
"""
import json, os, socket, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from srvlib import (PROTO, Client, Folder, check, finish, lamp, origin_of, read_frame, tls_socket, until, vmf, write_frame)  # noqa: E402

PW_OWNER = 'хозяйка-пароль-1'
PW_PETYA = 'петин пароль'
PW_ZINA = 'zina-pass-77'

MAP = vmf([lamp(10, '0 0 64', 'fonar'), lamp(11, '128 0 64'), lamp(12, '256 0 64')])
F = Folder('srv_basic', MAP, autosave=600)
F2 = Folder('srv_nomap', None)
ALL = [F, F2]

F.start()
check('ПЕРВЫЙ ЗАПУСК' in F.text(), 'first start prints the owner invitation')
code = F.owner_code()
check(bool(code) and len(code) == 12, f'owner invitation code in data/owner-invite.txt ({code})')
check(os.path.exists(F.dir + '/server.toml') and os.path.exists(F.dir + '/data/tls/cert.der'), 'config and certificate in the server folder')
users_json = F.dir + '/data/users.json'

# ---------------------------------------------------------------- TLS only
s = socket.create_connection(('127.0.0.1', F.port), timeout=10)
body = json.dumps({'t': 'hello', 'proto': PROTO, 'build': 'x', 'name': 'plain', 'proof': '', 'session': 'abcdefgh12', 'resume': None}).encode()
s.sendall(len(body + b'x').to_bytes(4, 'little') + b'\x00' + body)
got = b''
try:
    while True:
        c = s.recv(4096)
        if not c:
            break
        got += c
except OSError:
    pass
s.close()
check(b'"t"' not in got and b'challenge' not in got, f'a plain client gets no readable answer ({len(got)} bytes, starts {got[:8]!r})')
ts, fp = tls_socket(F.port)
kind, ch = read_frame(ts)
ts.close()
check(fp == F.fingerprint(), 'the certificate the client sees is the one in data/tls/fingerprint.txt')
check(ch.get('mode') == 'accounts' and ch.get('server_name') == 'Проверка' and ch.get('proto') == PROTO, f'challenge says accounts mode and the name ({ch})')

# ---------------------------------------------------------------- version
old = Client(F.port, 'кто-то', 'whatever1', proto=999)
check(old.first and old.first['t'] == 'refuse' and old.first['why'] == 'version' and f'протокол {PROTO}' in old.first['text'], f'another protocol is refused with the version needed ({old.first})')

# ---------------------------------------------------------------- first owner
own = Client(F.port, 'Хозяйка', PW_OWNER, invite=code.lower())
check(own.welcome and own.welcome['you']['role'] == 'owner' and own.welcome['you']['user'] == 'Хозяйка', 'the owner invitation makes an owner (code typed in lower case)')
check(own.map and '"fonar"' in own.map, 'the owner gets the map')
check(until('owner-invite.txt gone', lambda: not os.path.exists(F.dir + '/data/owner-invite.txt'), 5), 'owner-invite.txt is removed once the owner is in')
again = Client(F.port, 'Второй', 'pass12345', invite=code)
check(again.first and again.first['why'] == 'invite', 'an invitation works once')
check(PW_OWNER not in open(users_json, encoding='utf-8').read() and '$argon2id$' in open(users_json, encoding='utf-8').read(), 'users.json keeps an argon2id hash, not the password')

# ---------------------------------------------------------------- invitations
r = own.admin({'a': 'invite', 'role': 'editor'})
ed_code = r and r.get('invite')
check(r and r['ok'] and ed_code, f'owner makes an editor invitation ({r and r["text"]})')
r = own.admin({'a': 'invite', 'role': 'viewer'})
vw_code = r and r.get('invite')
check(r and r['ok'] and vw_code, 'owner makes a viewer invitation')
weak = Client(F.port, 'Петя', '123', invite=ed_code)
check(weak.first and weak.first['why'] == 'weak_password', 'a short password is refused, the invitation stays')
petya = Client(F.port, 'Петя', PW_PETYA, invite=ed_code)
check(petya.welcome and petya.welcome['you']['role'] == 'editor', 'editor Петя joins by invitation')
taken = Client(F.port, 'хозяйка', PW_ZINA, invite=vw_code)
check(taken.first and taken.first['why'] == 'name_taken', 'a taken name is refused (any case)')
zina = Client(F.port, 'Зина', PW_ZINA, invite=vw_code)
check(zina.welcome and zina.welcome['you']['role'] == 'viewer', 'viewer Зина joins by the same invitation after the refusal')
check(zina.welcome and zina.welcome['lease'] == [0, 0], 'a viewer gets no range of new ids')

wrong = Client(F.port, 'Петя', 'не тот пароль')
check(wrong.first and wrong.first['why'] == 'login' and wrong.first['text'] == 'Неверное имя или пароль', 'a wrong password is refused')
nobody = Client(F.port, 'Никто', 'не тот пароль')
check(nobody.first and nobody.first['text'] == 'Неверное имя или пароль', 'an unknown name gets the same words')

# ---------------------------------------------------------------- edits and roles
a = petya.move(10, '32 0 64')
check(a and a['t'] == 'ack', f'editor change accepted ({a})')
ap = own.wait(lambda m: m['t'] == 'applied' and m['seq'] == a['seq'], 10)
check(ap and ap['user'] == 'Петя' and ap['at'] > 0, f'the owner gets it with the name and the time ({ap and ap["user"]})')
check(zina.wait(lambda m: m['t'] == 'applied' and m['seq'] == a['seq'], 10) is not None, 'the viewer sees it too')
r = zina.move(11, '999 0 64')
check(r and r['t'] == 'reject' and r['why'] == 'role', f'viewer change refused ({r and r["why"]})')
check(origin_of(own.ent(11)) == '128 0 64', 'the refused change is not in the map')
zina.send({'t': 'save'})
zina.send({'t': 'hold', 'ids': [11]})
time.sleep(0.5)
check(not any(m['t'] == 'holds' for m in own.seen), 'a viewer holds nothing')
lease = own.lease
new_id = lease[0]
st = {'k': 'ent', 'v': {'kv': [['id', str(new_id)], ['classname', 'light'], ['origin', '64 64 64']], 'subs': ''}}
r = own.op([{'key': {'k': 'ent', 'v': new_id}, 'before': {'k': 'ent', 'v': None}, 'after': st}])
check(r and r['t'] == 'ack', 'owner adds a lamp in its id range')
check(petya.wait(lambda m: m['t'] == 'applied' and m['user'] == 'Хозяйка', 10) is not None, 'Петя gets the owner\'s lamp')
r = zina.admin({'a': 'invite', 'role': 'owner'})
check(r and not r['ok'], 'a viewer cannot make invitations')
r = petya.admin({'a': 'kick', 'user': 'Зина'})
check(r and not r['ok'], 'an editor cannot kick')
zina.send({'t': 'people'})
r = zina.wait(lambda m: m['t'] in ('people', 'admin_done'), 10)
check(r and r['t'] == 'admin_done' and not r['ok'], 'a viewer cannot list people')
own.send({'t': 'people'})
pp = own.wait(lambda m: m['t'] == 'people', 10)
names = {u['name']: u for u in pp['people']['users']} if pp else {}
check(set(names) == {'Хозяйка', 'Петя', 'Зина'} and names['Петя']['online'] and names['Петя']['changes'] == 1, f'the owner sees the people ({names and {k: (v["role"], v["online"], v["changes"]) for k, v in names.items()}})')

# ---------------------------------------------------------------- journal
j = zina.journal()
check(j and [e['user'] for e in j['entries'][:2]] == ['Хозяйка', 'Петя'], f'journal: newest first, right names ({j and [(e["seq"], e["user"], e["what"]) for e in j["entries"]]})')
check(j and 'fonar' in json.dumps(j['entries'][1], ensure_ascii=False), 'journal line names the thing (light «fonar»)')
j = own.journal(thing=10)
check(j and len(j['entries']) == 1 and j['entries'][0]['user'] == 'Петя', 'history of one thing: who changed it')
j = own.journal(user='петя')
check(j and len(j['entries']) == 1, 'journal of one person')

# ---------------------------------------------------------------- role change live
r = own.admin({'a': 'set_role', 'user': 'Зина', 'role': 'editor'})
rm = zina.wait(lambda m: m['t'] == 'role', 10)
check(r and r['ok'] and rm and rm['role'] == 'editor', f'role change reaches the person at once ({r and r["text"]})')
ls = zina.wait(lambda m: m['t'] == 'lease', 10)
check(ls and ls['range'][1] > ls['range'][0] > 0, 'made an editor, she gets a range of new ids')
r = zina.move(12, '256 32 64')
check(r and r['t'] == 'ack', 'after it Зина can edit')
r = own.admin({'a': 'set_role', 'user': 'Хозяйка', 'role': 'editor'})
check(r and not r['ok'] and 'хотя бы один хозяин' in r['text'], 'the last owner cannot step down')

# ---------------------------------------------------------------- take back a person's changes
petya.move(10, '40 0 64')
petya.move(11, '128 40 64')
zina.move(11, '128 50 64')  # after Петя: his change of 11 must stay
r = own.admin({'a': 'revert', 'user': 'Петя', 'count': 3})
check(r and r['ok'], f'revert: {r and r["text"]}')
time.sleep(0.5)
check(origin_of(own.ent(10)) == '0 0 64', 'Петя\'s two moves of lamp 10 taken back to the original')
check(origin_of(own.ent(11)) == '128 50 64', 'lamp 11, changed by Зина after him, left alone')
check(r and 'Не тронуто 1' in r['text'], 'the owner is told what was left alone')
j = own.journal(limit=3)
check(j and j['entries'][0].get('reverts') == 'Петя' and j['entries'][0]['user'] == 'Хозяйка', 'the journal names who took back whose changes')
check(petya.wait(lambda m: m['t'] == 'applied' and m['by'] == 0, 10) is not None, 'Петя sees his changes taken back')

# ---------------------------------------------------------------- kick, block, password
r = own.admin({'a': 'kick', 'user': 'Петя'})
k = petya.wait(lambda m: m['t'] == 'refuse', 10)
check(r and r['ok'] and k and k['why'] == 'kicked', f'kick: {k}')
petya = Client(F.port, 'Петя', PW_PETYA)
check(petya.welcome is not None, 'a kicked person may come back')
r = own.admin({'a': 'block', 'user': 'Петя'})
k = petya.wait(lambda m: m['t'] == 'refuse', 10)
check(r and r['ok'] and k and k['why'] == 'blocked', 'block sends the person away')
b = Client(F.port, 'Петя', PW_PETYA)
check(b.first and b.first['why'] == 'blocked', 'a blocked person cannot log in')
b = Client(F.port, 'Петя', 'wrong one')
check(b.first and b.first['why'] == 'login', 'a blocked name with a wrong password does not say it is blocked')
own.admin({'a': 'unblock', 'user': 'Петя'})
petya = Client(F.port, 'Петя', PW_PETYA)
check(petya.welcome is not None, 'unblocked, he logs in again')
r = own.admin({'a': 'reset_password', 'user': 'Петя'})
reset = r and r.get('invite')
check(r and r['ok'] and reset, 'password reset gives a code for him')
k = petya.wait(lambda m: m['t'] == 'refuse', 10)
check(k and k['why'] == 'login', f'the reset sends him away at once ({k})')
b = Client(F.port, 'Петя', PW_PETYA)
check(b.first and b.first['why'] == 'login', 'the old password stops working')
b = Client(F.port, 'Вася', 'new-password-1', invite=reset)
check(b.first and b.first['why'] == 'invite', 'the reset code is for Петя only')
petya = Client(F.port, 'Петя', 'new-password-1', invite=reset)
check(petya.welcome and petya.welcome['you']['role'] == 'editor', 'Петя sets a new password with the code, keeps his role')
petya.send({'t': 'password', 'old': 'new-password-1', 'new': PW_PETYA})
r = petya.wait(lambda m: m['t'] == 'admin_done', 15)
check(r and r['ok'], 'a person changes his own password')

# ---------------------------------------------------------------- hard kill in the middle of edits
acked = {}
for k in range(15):
    for c, i in ((petya, 10), (zina, 12)):
        o = f'{k * 8} {i} 64'
        a = c.move(i, o)
        if a and a['t'] == 'ack':
            acked[i] = (o, a['seq'])
last_seq = max(s for _, s in acked.values())
check(len(acked) == 2, f'30 changes accepted before the kill (last {last_seq})')
F.kill()
check(until('both lost', lambda: not petya.alive and not zina.alive, 15), 'the editors see the server gone')
F.start()
check('восстановлено изменений' in F.text(), 'the restarted server replays its journal')
petya = Client(F.port, 'Петя', PW_PETYA, session=petya.session)
check(petya.welcome and petya.welcome['seq'] >= last_seq, f'Петя reconnects with the same session (server at {petya.welcome and petya.welcome["seq"]})')
check(origin_of(petya.ent(10)) == acked[10][0] and origin_of(petya.ent(12)) == acked[12][0], 'no accepted change lost by the kill')
j = petya.journal(limit=4)
check(j and {e['user'] for e in j['entries']} == {'Петя', 'Зина'} and j['entries'][0]['seq'] == last_seq, 'the journal after the restart names the right people')
ts, fp2 = tls_socket(F.port)
ts.close()
check(fp2 == fp, 'the same certificate after a restart')

# ---------------------------------------------------------------- commands to the running server
import subprocess  # noqa: E402
out = subprocess.run([F.exe, 'users'], capture_output=True, timeout=30)
txt = out.stdout.decode('utf-8', 'replace')
check(out.returncode == 0 and 'Петя' in txt and 'сейчас на сервере' in txt, f'`rh-server users` asks the running server ({txt.strip()[:120]!r})')
out = subprocess.run([F.exe, 'invite', 'viewer'], capture_output=True, timeout=30)
txt = out.stdout.decode('utf-8', 'replace')
code2 = txt.split('):', 1)[1].split()[0] if '):' in txt else ''
v2 = Client(F.port, 'Гость', 'guest-pass', invite=code2)
check(v2.welcome and v2.welcome['you']['role'] == 'viewer', 'an invitation from the command line works')
v2.close()

# ---------------------------------------------------------------- too many wrong passwords
for k in range(5):
    Client(F.port, 'Зина', f'wrong {k}')
w = Client(F.port, 'Зина', PW_ZINA)
check(w.first and w.first['why'] == 'wait', f'after 5 wrong logins from one address it waits ({w.first and w.first["text"]})')

# ---------------------------------------------------------------- clean stop saves
petya.close()
code_ = F.stop()
check(code_ == 0, f'stop saves and exits 0 ({code_})')
saved = F.saved_text()
check(f'"origin" "{acked[10][0]}"' in saved and f'"origin" "{acked[12][0]}"' in saved, 'the saved map has the last accepted changes')
check(len(os.listdir(F.dir + '/data/backups')) >= 1, 'a dated copy of the previous map is in data/backups')

# ---------------------------------------------------------------- no map yet: the owner sends one
F2.start()
oc = F2.owner_code()
o2 = Client(F2.port, 'Хозяин', PW_OWNER, invite=oc)
check(o2.first and o2.first['t'] == 'no_map', f'no map: the owner is told so ({o2.first})')
r = o2.admin({'a': 'invite', 'role': 'editor'})
e2 = Client(F2.port, 'Редактор', 'password-2', invite=r['invite'])
check(e2.first and e2.first['why'] == 'nomap', 'others are refused until there is a map')
body = MAP.encode('utf-8')
o2.send({'t': 'upload', 'name': '../../Моя карта.vmf', 'bytes': len(body)})
write_frame(o2.sock, body, kind=1)
u = o2.wait(lambda m: m['t'] == 'uploaded', 30)
check(u and u['ok'], f'upload accepted ({u})')
check(o2.wait(lambda m: m['t'] == 'refuse' and m['why'] == 'reload', 10) is not None, 'after the upload everyone reconnects')
check(os.listdir(F2.dir + '/data/map').count('Моякарта.vmf') == 1, f'the map is in data/map under a cleaned name: {os.listdir(F2.dir + "/data/map")}')
check(not any('..' in n for n in os.listdir(F2.dir + '/data')), 'no path from the uploaded name')
e2 = Client(F2.port, 'Редактор', 'password-2')
check(e2.welcome and e2.map and '"fonar"' in e2.map, 'the editor gets the uploaded map')
e2.move(10, '7 7 64')
if os.name == 'nt':
    check(F2.stop() == 0, 'second server stops clean')
else:
    check(F2.term() == 0, 'SIGTERM stops the server clean')
    check('"origin" "7 7 64"' in open(F2.dir + '/data/map/Моякарта.vmf', encoding='utf-8').read(), 'the change before SIGTERM is in the saved map')

finish('server_basic', ALL)
