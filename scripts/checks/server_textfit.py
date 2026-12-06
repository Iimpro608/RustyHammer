"""The standing server's windows in the editor at interface scale 1.0, 1.25 and 1.5: connect, trust, «Кто что
сделал», «Люди сервера» with a new invitation, password and upload. Each is opened by real clicks on the menu
«Онлайн»; no text runs out of its box and no two lines of a box lie over each other (`ui` → `texts`).
One editor at a time, through ownport.py; the server is our own process in a sandbox folder.

    python -I scripts/checks/server_textfit.py [scales...]      (WF_COLLAB_EXE, RH_SERVER_EXE)
"""
import os, subprocess, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, check, until  # noqa: E402
import srvlib as S  # noqa: E402

L.CONTROL = range(42200, 42220)
S.PORTS = range(42220, 42240)
SCALES = [float(a) for a in sys.argv[1:]] or [1.0, 1.25, 1.5]
PW = 'хозяйка-пароль'


def audit(ed, where, start=False):
    ed.settle(6)
    time.sleep(0.2)
    t = ed.call(cmd='ui').get('texts') or {}
    cut, over = t.get('cut') or [], t.get('overlap') or []
    # The key-hint panel in the 3D view is cut at 1.5 in 1280x800 by the 0.9.1 build too: said, not failed, so
    # this check stays about the server windows. Marks are in window pixels, the audit in interface points.
    p = [v / ed.scale for v in ed.rect('keys:panel') or []]
    base = [c for c in cut if p and c.get('rect') and p[0] - 1 <= c['rect'][0] <= p[2] and p[1] - 1 <= c['rect'][1] <= p[3]]
    if base:
        print(f'     base cut at {where}: {[c["text"] for c in base][:4]}')
    cut = [c for c in cut if c not in base]
    ed.shot(where)
    # the start screen is painted outside the audit: there only the frame is looked at
    check((start or t.get('texts', 0) > 5) and not cut and not over,
          f'{where}: {t.get("texts", 0)} texts, cut {[c["text"] for c in cut][:4]}, overlap {[(o["a"], o["b"]) for o in over][:3]}')


def menu(ed, item):
    ed.key('Escape')
    ed.click('menu:Онлайн')
    ed.click(item)


L.init('srv_fit', editors=1)
S.SB = L.W
F = S.Folder('server', S.vmf([S.lamp(10, '0 0 64', 'fonar')]), map_name='dvor')
F.start()
code = F.owner_code()
first = True
for scale in SCALES:
    tag = f'{scale:g}'.replace('.', '_')
    ed = Ed(f'fit{tag}', scale=scale)
    ed.scale = scale
    try:
        until('editor up', lambda: ed.call(cmd='app', op='state') is not None, 120)
        ed.settle(20)
        # the start screen has its own button; the top menu comes with a map
        rs = (ed.call(cmd='ui') or {}).get('rects') or {}
        if 'start:server' in rs:
            ed.click('start:server')
        else:
            menu(ed, 'together:server')
        until('connect window', lambda: ed.rect('together:srv:addr'), 15)
        audit(ed, f's{tag}_connect', start=True)
        ed.collab('server', addr=f'127.0.0.1:{F.port}', user='Хозяйка', password=PW, invite=code if first else None)
        st = until('trust asked', lambda: (lambda s: s['phase'] == 'trust' and s)(ed.st()), 60)
        check(bool(st), f'{scale}: the editor asks to trust the server')
        audit(ed, f's{tag}_trust', start=True)
        ed.click('together:trust:yes')
        s = until('live', lambda: (lambda s: s['phase'] == 'live' and s)(ed.st()), 120)
        check(bool(s) and s.get('role') == 'owner', f'{scale}: in as the owner by a click on «Доверять»')
        first = False
        until('scene', lambda: ed.call(cmd='status').get('loaded'), 120)
        for item, where, ready in [('together:journal', 'journal', 'journal:refresh'), ('together:admin', 'admin', 'admin:refresh'),
                                   ('together:password', 'password', 'together:password:old'), ('together:upload', 'upload', 'together:upload:go')]:
            menu(ed, item)
            until(where, lambda: ed.rect(ready), 15)
            audit(ed, f's{tag}_{where}')
            if where == 'admin' and ed.rect('admin:invite:go'):
                ed.click('admin:invite:go')
                until('invite shown', lambda: ed.st().get('srvwin', {}).get('invite_shown'), 10)
                audit(ed, f's{tag}_admin_invite')
            ed.key('Escape')
            ed.key('Escape')
    finally:
        ed.kill()
F.stop()
L.finish('server_textfit')
