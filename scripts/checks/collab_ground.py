"""«Онлайн» and the ground: a standing server (rh-server in the sandbox) and two real editors on a map with ground.

Real clicks in both editors (the «Земля» group of the tool column, the brush card, strokes in the view); every row is
asserted in the data of the other editor's map (heights and texture blend read from its text, the map fingerprint),
and at the end in the file the server saved:
- A raises the ground with «Лепить»; B has the same heights; the stroke went as ground numbers, a few batches;
- B paints with «Красить»; A has the same blend;
- A makes an own texture from a picture, adds it to the ground palette and paints with it: B has the same blend
  material and numbers on every square, and the blend file with the texture in it;
- A and B sculpt the same piece of ground at once, apart and on the same spot: nothing is refused, both keep their
  work, both maps agree;
- A's Ctrl+Z takes back A's stroke only, in B too; Ctrl+Y brings it back;
- A and B hold strokes on overlapping ground for seconds at once, then A undoes: same maps, B's stroke whole;
- B made a viewer cannot sculpt: nothing reaches A, B's own map stays as the server's;
- B loses the link, sculpts meanwhile, comes back: A has B's stroke;
- the server is killed and started again: the ground is as before in both;
- the server stops and saves; its file opens in A to the same map.

    python -I scripts/checks/collab_ground.py [scale]     (WF_COLLAB_EXE: the editor, RH_SERVER_EXE: the server)
"""
import glob, json, os, re, subprocess, sys, threading, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
os.environ.setdefault('WF_WINDOW', '1280x800')
import collablib as L  # noqa: E402
from collablib import Ed, check, same, until  # noqa: E402
import srvlib as S  # noqa: E402
import terrain_h  # noqa: E402
from assetslib import brick, png  # noqa: E402

SCALE = float(sys.argv[1]) if len(sys.argv) > 1 else 1.0
L.CONTROL = range(42700, 42720)
NAME = f'collab_ground_{SCALE}'
L.init(NAME, 'ground')
GROUND_SRC = L.SB + '/sbassets/nm/maps/novaya_karta/novaya_karta.vmf'
text = open(GROUND_SRC, encoding='utf-8').read()
# the props need game content this sandbox has not got; the ground is what the run is about
text = re.sub(r'entity\r?\n\{\r?\n\t"id" "\d+"\r?\n\t"classname" "prop_static".*?\r?\n\}\r?\n', '', text, flags=re.S)
S.SB = L.W
F = S.Folder('server', text, map_name='obschaya', autosave=600)
PW = {'a': 'анин-пароль', 'b': 'борин-пароль', 'adm': 'админ-пароль'}


def cli(*words):
    return subprocess.run([F.exe, *words], capture_output=True, timeout=30).stdout.decode('utf-8', 'replace')


def code_of(t):
    return t.split('):', 1)[1].split()[0] if '):' in t else ''


def connect(ed, user, password, invite):
    until(f'{ed.who} up', lambda: ed.call(cmd='app', op='state') is not None, 120)
    ed.collab('server', addr=f'127.0.0.1:{F.port}', user=user, password=password, invite=invite)
    until(f'{ed.who} asks to trust', lambda: ed.st()['phase'] in ('trust', 'live'), 60)
    if ed.st()['phase'] == 'trust':
        ed.collab('trust', yes=True)
    s = until(f'{ed.who} live', lambda: (lambda s: s['phase'] == 'live' and s)(ed.st()), 120)
    until(f'{ed.who} scene', lambda: ed.call(cmd='status').get('loaded'), 120)
    # the server's window opens over the tool card; a person closes it with its cross
    r = until(f'{ed.who} server window', lambda: ed.rect('together:panel'), 10)
    if r:
        ed.inp({'move': [r[2] - 22, r[1] + 21]}, {'wait': 2}, {'click': 'left'}, frames=6)
        check(until(f'{ed.who} window closed', lambda: not ed.rect('together:panel'), 5) is not None, f'{ed.who}: the server window closes with its cross')
    return s


def copy_of(ed):
    p = f'{L.W}/{ed.who}_copy.vmf'
    ed.collab('save_copy', path=p)
    t = open(p, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    open(p, 'w', encoding='utf-8', newline='\n').write(t)
    return p


def heights(ed, pts):
    t = terrain_h.Terrain(copy_of(ed))
    return [round(t.height(x, y), 2) for x, y in pts]


def blend(path):
    """Every displacement's alpha rows, in file order."""
    text = open(path, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    return [terrain_h._rows(b, 'alphas') for b in terrain_h._blocks(text)]


def undo_n(ed):
    return len(ed.call(cmd='history')['undo'])


def view_mid(ed):
    v = ed.call(cmd='ui')['view_rect']
    return [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]


def screen(ed, p):
    """Where the ground at (x, y) is on screen, at its height when the run started."""
    x, y = p[0], p[1]
    return ed.call(cmd='house', op='screen', pts=[[x, y, h0.get((x, y), 0)]])['px'][0]


def take(ed, tool):
    """The tool from the «Земля» group of the column, as a person picks it."""
    ed.key('Escape')
    if not ed.rect(tool):
        ed.click('group:ground')
    if not until(tool, lambda: ed.rect(tool), 5):
        return False
    ed.click(tool)
    ed.settle(6)
    return ed.call(cmd='ui').get('tool') == 'Terrain'


def look(ed, cam):
    ed.call(cmd='camera', pos=cam[0], ang=cam[1])
    ed.settle(6)


def drag(at, n=30, dx=4):
    return [{'move': at}, {'wait': 3}, {'press': 'left'}] + [s for k in range(n) for s in ({'move': [at[0] + dx * (k % 8), at[1] - 2 * (k % 3)]}, {'wait': 1})] + [{'release': 'left'}]


def stroke(ed, brush, at, cam):
    """One stroke with `brush` of «Лепить» at `at`: whether it made one undo step."""
    if not take(ed, 'tool:Лепить'):
        return False
    until(f'{ed.who} brush card', lambda: ed.rect(f'terrain:brush:{brush}'), 10)
    ed.click(f'terrain:brush:{brush}')
    look(ed, cam)
    n0 = undo_n(ed)
    ed.inp(*drag(screen(ed, at)), frames=10)
    ok = until(f'{ed.who} stroke step', lambda: undo_n(ed) == n0 + 1, 10)
    ed.key('Escape')
    ed.call(cmd='tool', name='select')
    ed.settle(4)
    return ok


def ground_lines(since):
    """The server's history lines after change `since`: (seq, kinds of their items)."""
    out = []
    for root, _, files in os.walk(F.dir + '/data'):
        for fn in files:
            if re.match(r'history-\d+\.jsonl$', fn):
                for line in open(os.path.join(root, fn), encoding='utf-8', errors='replace'):
                    try:
                        e = json.loads(line)
                    except ValueError:
                        continue
                    if e['seq'] > since:
                        out.append((e['seq'], [it['key']['k'] for it in e['items']], len(line)))
    return sorted(out)


def seq_of(ed):
    return ed.st()['seq']


def card_box(ed):
    """The tool card's first row while the card is not scrolled: the top of what the card shows."""
    return ed.rect('terrain:brush:raise')


def pick_swatch(ed, pick, top):
    # the card is a short scroll box (shorter still at 1.25) and a mark keeps its rect when scrolled out of
    # sight: the pick is brought up to the card's top row and clicked in its upper part
    r = ed.rect(pick)
    for _ in range(16):
        r = ed.rect(pick)
        if not (r and top) or top[1] - 2 <= r[1] <= top[1] + 30:
            break
        ed.inp({'move': [(top[0] + top[2]) / 2, top[3]]}, {'wheel': -1.0 if r[1] > top[1] else 1.0}, frames=4)
    if not r:
        raise RuntimeError(f'no rect {pick}')
    ed.inp({'move': [(r[0] + r[2]) / 2, r[1] + min(18, (r[3] - r[1]) / 2)]}, {'wait': 2}, {'click': 'left'}, frames=6)

def mats(path):
    """The material of every displaced side, in file order."""
    text = open(path, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    return [re.search(r'"material" "([^"]+)"', b).group(1).upper() for b in terrain_h._blocks(text)]


def made(ed, stem):
    """The material of an own texture made from a picture, once its files are written."""
    d = next((p['dir'] for p in ed.call(cmd='assets', op='packs')['packs'] if p['name'] == 'Мои текстуры'), None)
    for v in sorted(glob.glob((d or '?') + f'/materials/**/{stem}*.vmt', recursive=True)):
        m = v.replace('\\', '/').split('/materials/', 1)[1][:-4]
        if not m.endswith(('_beneath', '_normal', '_b')):
            return m
    return None

P = (256, 256)        # A's first stroke
Q = (-768, -768)      # B's paint
PA, PB = (-40, 768), (560, 768)   # A and B at once, apart, one piece of ground between them
PS = (1280, -256)     # both at once on the same spot
R = (-1280, 1280)     # B while cut off
T = (-1280, -256)     # A's own texture
U, V = (256, -1280), (676, -1280)   # held together: brushes of 256 overlap, each centre outside the other
CAM = lambda p: ([p[0], p[1] - 700, 650], [40, 90])  # noqa: E731

h0 = {}
F.start()
owner_code = F.owner_code()
ed_code = code_of(cli('invite', 'editor'))
adm_code = code_of(cli('invite', 'owner'))
check(bool(owner_code and ed_code and adm_code), 'server: owner, editor and second owner invitations')
adm = S.Client(F.port, 'Админ', PW['adm'], invite=adm_code)
A = B = None
try:
    A = Ed('a', scale=SCALE)
    B = Ed('b', scale=SCALE)
    sa = connect(A, 'Аня', PW['a'], owner_code)
    sb = connect(B, 'Боря', PW['b'], ed_code)
    check(sa and sb and sb.get('role') == 'editor', f'A and B are on the server ({sa and sa.get("role")}, {sb and sb.get("role")})')
    check(same(A, B, timeout=20), 'both start from the same map')
    A.shot('0_joined')
    pts = [P, Q, PA, PB, PS, R, T, U, V]
    h0.update(zip(pts, heights(B, pts)))

    # ---------------------------------------------------------------- A raises, B sees the same heights
    seq0 = seq_of(A)
    acc0 = A.st()['accepted']
    check(stroke(A, 'raise', P, CAM(P)), 'A: «Земля» → «Лепить» → «Поднять» is open in «Онлайн» and a stroke is one undo step')
    A.shot('1_a_raised')
    check(A.quiet(15) and same(A, B), 'after A\'s stroke both hold the same map')
    ha, hb = heights(A, [P])[0], heights(B, [P])[0]
    check(hb > h0[P] + 4 and abs(ha - hb) < 0.01, f'B\'s ground at the stroke is up as high as A\'s ({h0[P]} -> A {ha}, B {hb})')
    look(B, CAM(P))
    B.shot('1_b_sees_raise')
    lines = ground_lines(seq0)
    kinds = sorted({k for _, ks, _ in lines for k in ks})
    size = sum(n for _, _, n in lines)
    batches = A.st()['accepted'] - acc0
    check(kinds == ['ground'] and 1 <= batches <= 4, f'the stroke went as ground numbers in {batches} batches ({kinds}, {size} bytes in the server history)')
    check(size < 400_000, f'a stroke is not the whole ground: {size} bytes')

    # ---------------------------------------------------------------- B paints, A sees the same blend
    look(B, CAM(Q))
    painted = None
    if take(B, 'tool:Красить'):
        before = blend(copy_of(B))
        look(B, CAM(Q))
        B.inp({'move': screen(B, Q)}, {'wait': 4}, frames=6)
        # a palette when the game's textures are at hand; without it the card offers the ground's own two
        picks = [f'paint:swatch:{i}' for i in range(4) if B.rect(f'paint:swatch:{i}')] or [m for m in ('terrain:paint:first', 'terrain:paint:second') if B.rect(m)]
        print('paint picks:', picks, (B.call(cmd='ui').get('terrain') or {}).get('pair'))
        box = card_box(B)
        for pick in picks:
            pick_swatch(B, pick, box)
            look(B, CAM(Q))
            n0 = undo_n(B)
            B.inp(*drag(screen(B, Q)), frames=10)
            until('paint step', lambda: undo_n(B) == n0 + 1, 6)
            B.quiet(10)
            now = blend(copy_of(B))
            if now != before:
                painted = now
                break
        B.shot('2_b_painted')
        B.key('Escape')
        B.call(cmd='tool', name='select')
    check(painted is not None, 'B: «Земля» → «Красить» with a texture picked on the card changes the blend of the ground')
    check(B.quiet(15) and same(A, B), 'after B\'s paint both hold the same map')
    check(painted is not None and blend(copy_of(A)) == painted, 'A has exactly B\'s blend')
    look(A, CAM(Q))
    A.shot('2_a_sees_paint')

    # ---------------------------------------------------------------- A paints with an own texture, B gets blend and texture
    own_tex = own_blend = None
    pic = f'{L.W}/redtile.png'
    png(pic, 128, 128, brick)
    A.inp({'move': view_mid(A)}, {'drag_file': pic}, frames=2)
    A.inp({'drop': pic}, frames=8)
    card = until('the card', lambda: (A.call(cmd='assets', op='state').get('cards') or [None])[0], 20)
    if card:
        A.call(cmd='assets', op='card', id=card['id'], title='redtile', usage='wall')
        A.click('card:create', frames=8)
        own_tex = until('own texture made', lambda: made(A, 'redtile'), 90)
    check(bool(own_tex), f'A makes an own texture from a picture in «Онлайн»: {own_tex}')
    A.call(cmd='brush', op='clear')
    A.call(cmd='face', op='clear')
    A.key('Escape')
    if own_tex and take(A, 'tool:Красить'):
        # the tile the «Другая…» window adds, as one change of the map
        A.call(cmd='disp', op='paint_add', material=own_tex)
        check(until('the tile in B', lambda: own_tex.lower() in str(B.call(cmd='disp', op='palette').get('extras') or '').lower(), 20) is not None, 'the new tile of the ground palette reaches B')
        tiles = [s[0] for s in (A.call(cmd='ui').get('terrain_tool') or {}).get('swatches') or []]
        i = next((k for k, t in enumerate(tiles) if t.lower() == own_tex.lower()), None)
        if i is not None:
            pick_swatch(A, f'paint:swatch:{i}', card_box(A))
            look(A, CAM(T))
            n0 = undo_n(A)
            A.inp(*drag(screen(A, T)), frames=10)
            until('own paint step', lambda: undo_n(A) == n0 + 1, 10)
            A.quiet(15)
            A.shot('2b_a_own_paint')
            A.key('Escape')
            A.call(cmd='tool', name='select')
            ma = mats(copy_of(A))
            own_blend = next((m for m in ma if m.startswith('RH_')), None)
    check(bool(own_blend), f'A: a stroke with the own texture lays the map\'s own blend on the ground ({own_blend})')
    check(A.quiet(15) and same(A, B, timeout=20), 'after A\'s own paint both hold the same map')
    pb = copy_of(B)
    check(bool(own_blend) and mats(pb) == mats(copy_of(A)) and blend(pb) == blend(copy_of(A)), 'B has the same materials and blend on every square')
    knows = own_blend and until('B knows the blend', lambda: any(p[0].upper() == own_blend and p[2].lower() == own_tex.lower() for p in B.call(cmd='disp', op='palette').get('pairs') or []), 60)
    check(bool(knows), f'B has the blend file and reads the own texture in it ({own_blend} / {own_tex})')
    look(B, CAM(T))
    B.shot('2b_b_sees_own_paint')

    # ---------------------------------------------------------------- both at once on one piece of ground
    rej = (A.st().get('rejected', 0), B.st().get('rejected', 0))
    for ed, p in ((A, PA), (B, PB)):
        take(ed, 'tool:Лепить')
        ed.click('terrain:brush:raise')
        look(ed, CAM(p))
    A.call(cmd='input', steps=drag(screen(A, PA), 60, 3))
    B.call(cmd='input', steps=drag(screen(B, PB), 60, -3))
    A.settle(10)
    B.settle(10)
    check(A.quiet(15) and B.quiet(15) and same(A, B, timeout=20), 'A and B sculpt one piece of ground at once: both maps agree after')
    rej2 = (A.st().get('rejected', 0), B.st().get('rejected', 0))
    check(rej2 == rej, f'nothing of either stroke is refused (refused before {rej}, after {rej2}; {A.st().get("refused", [])[-1:]} {B.st().get("refused", [])[-1:]})')
    ha2 = heights(B, [PA, PB])
    check(ha2[0] > h0[PA] + 4 and ha2[1] > h0[PB] + 4, f'both keep their work: A\'s spot {h0[PA]} -> {ha2[0]}, B\'s spot {h0[PB]} -> {ha2[1]}')
    A.shot('3_a_both')
    B.shot('3_b_both')
    # on the very same spot, one raising, one lowering: the server's order decides, nobody's map differs
    take(B, 'tool:Лепить')
    B.click('terrain:brush:lower')
    look(A, CAM(PS))
    look(B, CAM(PS))
    A.call(cmd='input', steps=drag(screen(A, PS), 40, 2))
    B.call(cmd='input', steps=drag(screen(B, PS), 40, -2))
    A.settle(10)
    B.settle(10)
    check(A.quiet(15) and B.quiet(15) and same(A, B, timeout=20), 'raising and lowering the same spot at once: both maps agree')
    rej3 = (A.st().get('rejected', 0), B.st().get('rejected', 0))
    check(rej3 == rej, f'and nothing is refused ({rej3})')
    hs = heights(A, [PS])[0]
    check(hs == heights(B, [PS])[0], f'the same height there in both ({h0[PS]} -> {hs})')
    for ed in (A, B):
        ed.key('Escape')
        ed.call(cmd='tool', name='select')
        ed.settle(4)

    # ---------------------------------------------------------------- A's undo takes back A's stroke only
    # A's last step is the stroke on PS; one more back is the stroke at PA, next to B's
    look(A, CAM(PA))
    A.inp({'move': view_mid(A)}, frames=2)
    A.ctrl('Z')
    A.ctrl('Z')
    back = until('A\'s strokes undone in B', lambda: (lambda h: abs(h[0] - h0[PA]) < 0.5 and h)(heights(B, [PA, PB])), 15)
    check(bool(back), f'A\'s Ctrl+Z puts A\'s ground back in B ({back})')
    check(bool(back) and abs(back[1] - ha2[1]) < 0.01, f'B\'s stroke next to it stays ({ha2[1]} -> {back and back[1]})')
    check(same(A, B), 'after the undo both maps agree')
    A.shot('4_a_undone')
    A.ctrl('Y')
    check(until('A\'s stroke again in B', lambda: heights(B, [PA])[0] > h0[PA] + 4, 15) is not None, 'Ctrl+Y in A raises it in B again')
    A.ctrl('Y')
    check(A.quiet(10) and same(A, B), 'after the redo both maps agree')

    # ---------------------------------------------------------------- held together for seconds, then A's undo
    # A and B raise overlapping ground at the same time, each stroke held about three seconds (several batches
    # each); then A takes its stroke back: both maps agree, B's stroke is whole, A's centre is back
    for ed, p in ((A, U), (B, V)):
        take(ed, 'tool:Лепить')
        ed.click('terrain:brush:raise')
        look(ed, CAM(p))
        # at 1.25 the weather offer stands where B's stroke goes
        ed.click('daylight:offer_no') if ed.rect('daylight:offer_no') else None
        ed.settle(4)
    hold =lambda ed, p: drag(screen(ed, p), 100, 2)[:3] + [s for k in range(100) for s in ({'move': [screen(ed, p)[0] + 2 * (k % 6), screen(ed, p)[1]]}, {'sleep': 30})] + [{'release': 'left'}]  # noqa: E731
    steps = {A: hold(A, U), B: hold(B, V)}
    runs = [threading.Thread(target=lambda e=e: e.call(cmd='input', steps=steps[e])) for e in (A, B)]
    for t in runs:
        t.start()
    for t in runs:
        t.join()
    A.settle(10)
    B.settle(10)
    check(A.quiet(15) and B.quiet(15) and same(A, B, timeout=20), 'held together on overlapping ground: both maps agree')
    held = heights(B, [U, V])
    check(held[0] > h0[U] + 4 and held[1] > h0[V] + 4, f'both strokes are in ({h0[U]} -> {held[0]}, {h0[V]} -> {held[1]})')
    for ed in (A, B):
        ed.key('Escape')
        ed.call(cmd='tool', name='select')
        ed.settle(4)
    A.inp({'move': view_mid(A)}, frames=2)
    A.ctrl('Z')
    back = until('A\'s held stroke undone in B', lambda: (lambda h: abs(h[0] - h0[U]) < 0.5 and h)(heights(B, [U, V])), 15)
    check(bool(back), f'A\'s Ctrl+Z takes its held stroke back in B ({back})')
    check(A.quiet(10) and same(A, B, timeout=20), 'after that undo both maps agree')
    hv = heights(A, [V])[0]
    check(abs(hv - held[1]) < 0.01, f'B\'s stroke is whole ({held[1]} -> {hv})')
    A.shot('4b_a_undo_after_held')
    B.shot('4b_b_after_a_undo')

    # ---------------------------------------------------------------- a viewer cannot sculpt
    r = adm.admin({'a': 'set_role', 'user': 'Боря', 'role': 'viewer'})
    check(r and r['ok'] and until('B is a viewer', lambda: B.st().get('role') == 'viewer', 10), 'B made a viewer knows it at once')
    da = A.digest()
    took = take(B, 'tool:Лепить')
    look(B, CAM(R))
    B.inp(*drag(screen(B, R)), frames=10)
    time.sleep(2)
    B.shot('5_viewer')
    check(not took, 'the viewer does not get «Лепить»')
    check(A.digest() == da, 'nothing of the viewer\'s reaches A')
    check(until('B as the server', lambda: B.st()['unsent_things'] == 0 and B.digest() == da, 10), 'the viewer\'s own map stays as the server\'s')
    adm.admin({'a': 'set_role', 'user': 'Боря', 'role': 'editor'})
    until('B editor again', lambda: B.st().get('role') == 'editor', 10)
    B.key('Escape')

    # ---------------------------------------------------------------- B cut off sculpts, comes back
    B.collab('drop')
    until('B off', lambda: B.st()['phase'] != 'live', 10)
    check(stroke(B, 'raise', R, CAM(R)), 'cut off: B still sculpts, one step')
    B.shot('6_b_offline')
    check(until('B back', lambda: B.st()['phase'] == 'live', 40) is not None, 'B gets back by itself')
    check(until('B\'s stroke in A', lambda: heights(A, [R])[0] > h0[R] + 4, 20) is not None, 'the stroke B made while cut off reaches A')
    check(same(A, B, timeout=20), 'after the return both maps agree')
    look(A, CAM(R))
    A.shot('6_a_sees_offline_stroke')

    # ---------------------------------------------------------------- the server is killed and started again
    want = heights(A, pts)
    dig = A.digest()
    F.kill()
    until('A off', lambda: A.st()['phase'] != 'live', 30)
    F.start()
    check(until('both back', lambda: A.st()['phase'] == 'live' and B.st()['phase'] == 'live', 90) is not None, 'server killed and started: both editors get back by themselves')
    check(same(A, B, timeout=20) and A.digest() == dig, 'after the restart the map is the one both had')
    check(heights(B, pts) == want, f'the ground is where it was ({want})')
    adm = S.Client(F.port, 'Админ', PW['adm'])
    B.shot('7_after_restart')

    # ---------------------------------------------------------------- stop, save, open
    adm.close()
    code = F.stop()
    check(code == 0, f'the server stops and saves ({code})')
    saved = f'{L.W}/saved.vmf'
    t = open(F.map, encoding='utf-8', errors='replace').read().replace('\r\n', '\n')
    open(saved, 'w', encoding='utf-8', newline='\n').write(t)
    fh = [round(terrain_h.Terrain(saved).height(x, y), 2) for x, y in pts]
    check(fh == want, f'the saved file has the same ground ({fh})')
    A.collab('leave')
    A.call(cmd='app', op='open', path=F.map, force=True)
    until('A reopened', lambda: A.call(cmd='status').get('loaded') and os.path.samefile(A.call(cmd='status').get('map'), F.map), 60)
    A.settle(10)
    check(A.digest() == dig, 'save -> open: the server\'s file opens in A to the same map both had')
    look(A, CAM(P))
    A.shot('8_reopened')
finally:
    for e in (A, B):
        if e:
            e.kill()
    if F.proc and F.proc.poll() is None:
        F.kill()

L.finish(NAME)
