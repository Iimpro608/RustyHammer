"""The map's shared content on a standing server, without an editor: an editor's files are taken whole and checked
by their hash, everyone gets the list, a viewer downloads but cannot add, too big / forbidden / renamed / outside
the folders are refused in words, a hard kill in the middle of a file goes on from where it stopped, a late joiner
gets the list, the owner takes a line off. The server is our own process in a sandbox folder."""
import hashlib, os, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from srvlib import (PART, Client, Folder, check, finish, lamp, part_frame, sha, until, vmf)  # noqa: E402

PW_OWNER, PW_PETYA, PW_ZINA = 'хозяйка-пароль-1', 'petya-pass-2', 'zina-pass-3'


def blob(head, n, seed):
    return head + hashlib.shake_256(seed.encode()).digest(n)


MDL = blob(b'IDST', 600_000, 'box model')
VTF = blob(b'VTF\0', 300_000, 'box texture')
VMT = '"VertexLitGeneric"\n{\n\t"$basetexture" "rh_test/box"\n}\n'.encode()
BIG = blob(b'IDST', 1_600_000, 'too big')
RESUMED = blob(b'IDSV', 900_000, 'vvd that breaks off')

F = Folder('content', vmf([lamp(10, '0 0 0')]), content={'file': 1})
F.start()
code = F.owner_code()
own = Client(F.port, 'Хозяйка', PW_OWNER, invite=code)
check(own.welcome is not None, 'the owner is in')
first = own.wait(lambda m: m['t'] == 'contents', 10)
check(first is not None and first['full'] and first['entries'] == [], f'the content list comes after welcome, empty at first ({first})')
ed_code = own.admin({'a': 'invite', 'role': 'editor'})['invite']
vw_code = own.admin({'a': 'invite', 'role': 'viewer'})['invite']
petya = Client(F.port, 'Петя', PW_PETYA, invite=ed_code)
zina = Client(F.port, 'Зина', PW_ZINA, invite=vw_code)
check(petya.welcome is not None and zina.welcome is not None, 'an editor and a viewer are in')

# --- an editor shares a model with its material and texture; one file it lacks itself
w, stored = petya.share([('models/rh_test/box.mdl', MDL), ('materials/rh_test/box.vmt', VMT), ('materials/rh_test/box.vtf', VTF)],
                        missing=['materials/rh_test/gone.vmt'])
check(w is not None and len(w['want']) == 3 and not w['refused'] and all(x['from'] == 0 for x in w['want']), f'the server wants all three files from the start ({w})')
check(len(stored) == 3 and all(s and s['ok'] for s in stored), f'all three are kept after their hash is checked ({stored})')
lines = {}
t0 = time.time()
while len(lines) < 4 and time.time() - t0 < 20:
    m = own.wait(lambda m: m['t'] == 'contents', 1)
    if m:
        lines.update({e['path']: e for e in m['entries']})
check(len(lines) == 4, f'the others get the new lines ({sorted(lines)})')
check(lines.get('models/rh_test/box.mdl', {}).get('hash') == sha(MDL) and lines['models/rh_test/box.mdl']['user'] == 'Петя', 'a line names the file by its hash and who added it')
gone = lines.get('materials/rh_test/gone.vmt', {})
check(bool(gone.get('refused')) and gone.get('user') == 'Петя' and not gone.get('hash'), f'a file the sender lacks is listed as not there, with who placed it ({gone})')

# --- the viewer downloads, cannot add
got = zina.download(sha(MDL), len(MDL))
check(got == MDL, 'the viewer downloads the model whole, by pieces of 1 MB')
check(zina.download(sha(VMT), len(VMT)) == VMT, 'and the material')
w = zina.offer([('models/rh_test/mine.mdl', blob(b'IDST', 10, 'z'))])
check(w is not None and not w['want'] and w['refused'] and w['refused'][0]['why'] == 'role', f'a viewer cannot add content ({w})')
zina.sock.sendall(part_frame(sha(MDL), 0, MDL[:100]))
check(until('the viewer is cut off', lambda: not zina.alive, 10), 'a viewer sending file bytes is cut off')

# --- refusals in words
w = petya.offer([('models/rh_test/big.mdl', BIG)])
r = w and w['refused']
check(bool(r) and r[0]['why'] == 'big' and 'больше предела' in r[0]['text'], f'a file over the limit is refused in words ({r})')
m = own.wait(lambda m: m['t'] == 'contents' and any(e['path'] == 'models/rh_test/big.mdl' for e in m['entries']), 10)
big = m and [e for e in m['entries'] if e['path'] == 'models/rh_test/big.mdl'][0]
check(big and 'больше предела' in (big.get('refused') or '') and big['user'] == 'Петя', f'everyone sees the file will not come, why, and who placed it ({big})')
w = petya.offer([('lua/autorun/evil.lua', b'print("x")'), ('materials/run.exe', b'MZ\x90\x00'), ('models/../../evil.mdl', MDL[:100]),
                 ('models/rh_test/a/../../../x.mdl', MDL[:100]), ('c:/windows/x.mdl', MDL[:100])])
whys = [x['why'] for x in (w['refused'] if w else [])]
check(whys == ['path', 'kind', 'path', 'path', 'path'] and not w['want'], f'scripts, programs and paths out of the folders are refused ({whys})')
fake = b'MZ\x90\x00' + b'\0' * 2000
w, stored = petya.share([('materials/rh_test/fake.vtf', fake)])
check(len(stored) == 1 and stored[0] and not stored[0]['ok'] and 'не то' in stored[0]['text'], f'a program renamed to a texture is refused by its first bytes ({stored})')
w = petya.offer([('models/rh_test/box.mdl', blob(b'IDST', 1000, 'other'))])
check(w and w['refused'] and w['refused'][0]['why'] == 'taken', 'the same path with other bytes keeps the first file')

# --- a hard kill in the middle of a file
w = petya.offer([('models/rh_test/box.vvd', RESUMED)])
check(w and len(w['want']) == 1, 'a fourth file is wanted')
m = own.wait(lambda m: m['t'] == 'contents' and any(e['path'] == 'models/rh_test/box.vvd' for e in m['entries']), 10)
check(m and m['entries'][0].get('coming') and m['entries'][0]['hash'] == sha(RESUMED), f'the others hear at once that it is coming ({m})')
petya.send_parts(RESUMED, 0, 2 * PART)
m = petya.wait(lambda m: m['t'] == 'got', 10)
until('the server holds what was sent', lambda: os.path.getsize(f'{F.dir}/data/map/poligon.together/content/parts/{sha(RESUMED)}.part') >= 2 * PART, 10)
F.kill()
check(until('the editor sees the server gone', lambda: not petya.alive, 15), 'the server is killed in the middle of a file')
F.start()
petya = Client(F.port, 'Петя', PW_PETYA)
full = petya.wait(lambda m: m['t'] == 'contents', 10)
check(full and full['full'] and len(full['entries']) == 5, f'after the restart the list is whole ({full and len(full["entries"])})')
w = petya.offer([('models/rh_test/box.vvd', RESUMED)])
check(w and w['want'] and w['want'][0]['from'] == 2 * PART, f'the file goes on from where it broke off ({w})')
petya.send_parts(RESUMED, w['want'][0]['from'])
s = petya.wait(lambda m: m['t'] == 'stored', 20)
check(s and s['ok'], f'and is kept whole ({s})')

# --- a late joiner gets everything
late = Client(F.port, 'Хозяйка', PW_OWNER)
full = late.wait(lambda m: m['t'] == 'contents', 10)
entries = {e['path']: e for e in (full['entries'] if full else [])}
check(len(entries) == 6, f'a late joiner gets the whole list ({sorted(entries)})')
ok = all(late.download(e['hash'], e['bytes']) is not None and e['hash'] for e in entries.values() if not e.get('refused'))
got_vvd = late.download(sha(RESUMED), len(RESUMED))
check(ok and got_vvd == RESUMED, 'and every file in it, the resumed one byte for byte')

# --- the owner takes a line off; an editor cannot
petya.send({'t': 'unshare', 'path': 'models/rh_test/box.vvd'})
a = petya.wait(lambda m: m['t'] == 'admin_done', 10)
check(a and not a['ok'], 'an editor cannot take content off the list')
late.send({'t': 'unshare', 'path': 'models/rh_test/box.vvd'})
a = late.wait(lambda m: m['t'] == 'admin_done', 10)
u = petya.wait(lambda m: m['t'] == 'unshared', 10)
check(a and a['ok'] and u and u['paths'] == ['models/rh_test/box.vvd'] and u['by'] == 'Хозяйка', f'the owner takes a line off and everyone hears ({a}, {u})')
check(late.download(sha(RESUMED), len(RESUMED)) is None, 'a file off the list is not served any more')
check(not os.path.exists(f'{F.dir}/data/map/poligon.together/content/blobs/{sha(RESUMED)[:2]}/{sha(RESUMED)}'), 'and its bytes are gone from the server')

for c in (own, petya, late):
    c.close()
code = F.stop()
check(code == 0, f'the server stops cleanly ({code})')
F.start()
again = Client(F.port, 'Хозяйка', PW_OWNER)
full = again.wait(lambda m: m['t'] == 'contents', 10)
check(full and len(full['entries']) == 5, 'the list survives a stop and a start')
again.close()
F.stop()
finish('server_content', [F])
