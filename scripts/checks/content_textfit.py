"""The map's shared content in the editor at interface scale 1.0, 1.25 and 1.5: the line «Загружается содержимое:
3 из 12» while files come, and the owner's window «Общее содержимое карты» opened by real clicks on the menu
«Править вместе», with sizes, who added each file and a file that did not come. No text runs out of its box and no
two lines of a box lie over each other (`ui` → `texts`). The files are put on the server by a headless editor.

    python -I scripts/checks/content_textfit.py [scales...]      (WF_COLLAB_EXE, RH_SERVER_EXE)
"""
import hashlib, os, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, check, until  # noqa: E402
import srvlib as S  # noqa: E402

L.CONTROL = range(42240, 42260)
S.PORTS = range(42260, 42280)
SCALES = [float(a) for a in sys.argv[1:]] or [1.0, 1.25, 1.5]
PW, PW_P = 'хозяйка-пароль', 'петин-пароль'


def audit(ed, where):
    ed.settle(6)
    time.sleep(0.2)
    t = ed.call(cmd='ui').get('texts') or {}
    cut, over = t.get('cut') or [], t.get('overlap') or []
    ed.shot(where)
    check(t.get('texts', 0) > 3 and not cut and not over,
          f'{where}: {t.get("texts", 0)} texts, cut {[c["text"] for c in cut][:4]}, overlap {[(o["a"], o["b"]) for o in over][:3]}')


def blob(head, n, seed):
    return head + hashlib.shake_256(seed.encode()).digest(n)


L.init('content_fit')
S.SB = L.W
F = S.Folder('server', S.vmf([S.lamp(10, '0 0 64', 'fonar')]), map_name='dvor', content={'file': 8})
F.start()
code = F.owner_code()
# the first owner comes headless and makes an editor; the editor shares files and a name it lacks
own = S.Client(F.port, 'Хозяйка', PW, invite=code)
ed_code = own.admin({'a': 'invite', 'role': 'editor'})['invite']
petya = S.Client(F.port, 'Петя', PW_P, invite=ed_code)
files = [(f'models/rh_fit/crate_number_{k:02d}_with_a_long_name.mdl', blob(b'IDST', 4_000_000, f'm{k}')) for k in range(12)]
files += [('materials/rh_fit/old_brick_wall_painted.vmt', '"LightmappedGeneric"\n{\n\t"$basetexture" "rh_fit/x"\n}\n'.encode())]
w, stored = petya.share(files, missing=['materials/rh_fit/not_at_the_sender.vmt'])
check(len(stored) == len(files) and all(s and s['ok'] for s in stored), f'{len(files)} files on the server')
w = petya.offer([('models/rh_fit/very_big_statue.mdl', blob(b'IDST', 9_000_000, 'big'))])
check(bool(w and w['refused']), 'and one too big for it')
petya.close()
own.close()
for scale in SCALES:
    tag = f'{scale:g}'.replace('.', '_')
    ed = Ed(f'fit{tag}', scale=scale)
    try:
        until('editor up', lambda: ed.call(cmd='app', op='state') is not None, 120)
        ed.collab('server', addr=f'127.0.0.1:{F.port}', user='Хозяйка', password=PW)
        st = until('trust or live', lambda: (lambda s: s['phase'] in ('trust', 'live') and s)(ed.st()), 60)
        if st and st['phase'] == 'trust':
            ed.collab('trust', yes=True)
        until('live', lambda: ed.st()['phase'] == 'live', 120)
        line = until('the progress line', lambda: ed.rect('content:progress:0'), 30, step=0.02)
        check(bool(line), f'{scale}: «Загружается содержимое» shows while the files come')
        if line:
            ed.shot(f's{tag}_progress_raw')
            t = ed.call(cmd='ui').get('texts') or {}
            check(not t.get('cut') and not t.get('overlap'), f'{scale}: the line fits ({t.get("cut")}, {t.get("overlap")})')
        until('scene', lambda: ed.call(cmd='status').get('loaded'), 120)
        ed.click('menu:Править вместе')
        item = ed.rect('together:content')
        ed.click('together:content')
        shown = until('list window', lambda: ed.rect('content:list'), 8)
        if not shown:
            ed.shot(f's{tag}_miss')
        check(bool(shown), f'{scale}: «Общее содержимое…» opens the window on the first click (item at {item})')
        audit(ed, f's{tag}_list')
        rects = ed.call(cmd='ui').get('rects') or {}
        check(any(k.startswith('content:remove:') for k in rects), f'{scale}: the owner has «Убрать» on the lines')
        check(sum(1 for k in rects if k.startswith('content:row:')) >= 5, f'{scale}: the lines are there')
    finally:
        ed.kill()
F.stop()
L.finish('content_textfit')
