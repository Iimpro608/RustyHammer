"""«Онлайн»: the others as heads. A server on 127.0.0.1 and editors A and B on it; B looks at A's head from
near, far, the side and behind, with pretend people beside it, while A changes something, in game light, with
the heads turned off, and from an editor C that has no heads folder (balls, nothing breaks). Frames by
window_shot only: how a head looks is judged by eye.

    WF_SANDBOX=<scratch> WF_COLLAB_EXE=<built exe> python -I scripts/checks/collab_heads.py
"""
import os, sys, time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import collablib as L  # noqa: E402
from collablib import Ed, box, check, until  # noqa: E402

L.init('sbcollab_heads', 'heads', editors=2)
FLOOR = 'CONCRETE/CONCRETEFLOOR001A'
L.write_map(
    [box(-2048, -2048, -16, 2048, 2048, 0, FLOOR, 2), box(-64, 160, 0, 64, 192, 192, L.WALL, 20), box(300, -300, 0, 364, -236, 64, L.WALL, 40)],
    'entity\n{\n\t"id" "1100"\n\t"classname" "info_player_start"\n\t"angles" "0 0 0"\n\t"origin" "-600 -600 8"\n}\n'
    'entity\n{\n\t"id" "1101"\n\t"classname" "light"\n\t"_light" "255 240 220 300"\n\t"origin" "-200 0 96"\n}\n')

A_POS = [0, 0, 120]
srv = A = B = C = None


def peer(ed, name):
    return next((p for p in ed.st()['peers'] if p['name'] == name), None)


def look(ed, pos, ang, frames=40):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(frames)


def a_at(pos, ang):
    """A stands there and B has heard it."""
    A.call(cmd='camera', pos=pos, ang=ang)
    A.settle(4)
    until('B hears A', lambda: (lambda p: p and p['look'] and all(abs(p['look']['pos'][i] - pos[i]) < 1 for i in range(3)))(peer(B, 'Аня')), 10)


def pick(person, server, n):
    """heads.rs pick(), counted here on its own."""
    m = (1 << 64) - 1
    h = 0xcbf29ce484222325
    for b in server.strip().lower().encode() + b'\0' + person.strip().lower().encode():
        h = ((h ^ b) * 0x100000001b3) & m
    h ^= h >> 29
    h = (h * 0xbf58476d1ce4e5b9) & m
    h ^= h >> 32
    return h % n


def head_of(ed, name):
    p = peer(ed, name)
    return (p or {}).get('head') or {}


try:
    srv = L.Server()
    A = Ed('a')
    A.join('Аня', srv.port)
    B = Ed('b')
    B.join('Боря', srv.port)
    a_at(A_POS, [0, -90])

    # ---------------------------------------------------------------- B in front of A, near and far
    look(B, [0, -110, 120], [0, 90])
    h = until('A shown as a head on B', lambda: head_of(B, 'Аня').get('shown') and head_of(B, 'Аня'), 20)
    check(bool(h), f'B draws A as a head: {head_of(B, "Аня")}')
    hb = head_of(A, 'Боря')
    check(hb.get('lib') == 'ready', f'A has the heads too: {hb}')
    # the face does not hang on the room code (a secret) nor on how it was typed
    ha = head_of(B, 'Аня')
    check('key_tag' not in ha and 'key' not in ha, f'nothing of the key in the status: {ha}')
    B.settle(30)
    B.shot('1_near')
    look(B, [0, -260, 140], [5, 90])
    B.shot('2_mid')
    look(B, [0, -1400, 260], [6, 90])
    B.shot('3_far')
    # ---------------------------------------------------------------- side and back
    look(B, [180, 0, 120], [0, 180])
    B.shot('4_side')
    look(B, [0, 110, 125], [0, -90], frames=10)
    B.shot('5_back')
    # A looks down and up: the head tips
    a_at(A_POS, [45, -90])
    look(B, [0, -140, 120], [0, 90])
    B.shot('6_a_looks_down')
    a_at(A_POS, [0, -90])
    # B flies into A: the head steps aside (no face over the whole view), and no ball comes instead
    look(B, [A_POS[0] + 8, A_POS[1] - 12, A_POS[2]], [0, 90], frames=20)
    hn = head_of(B, 'Аня')
    check(hn.get('ready') and not hn.get('shown'), f'cameras together: the head is hidden, not a ball: {hn}')
    B.shot('6b_close')

    # ---------------------------------------------------------------- the mouth: A changes the map
    look(B, [0, -110, 120], [0, 90], frames=20)
    A.call(cmd='brush', op='select', ids=[40])
    A.settle(3)
    A.key('Delete')
    until('B hears the change', lambda: (peer(B, 'Аня') or {}).get('edited_ago') is not None, 10)
    B.settle(6)
    B.shot('7_a_changes')
    e = (peer(B, 'Аня') or {}).get('edited_ago')
    check(e is not None and e < 3, f'B knows A just changed something: {e}')

    # ---------------------------------------------------------------- three heads, then eight
    B.collab('puppet', peer=9001, name='Вика', pos=[-70, 10, 125], ang=[0, -80])
    B.collab('puppet', peer=9002, name='Гена', pos=[75, -10, 110], ang=[-10, -110])
    look(B, [0, -190, 130], [3, 90])
    B.shot('8_three')
    B.collab('puppet', peer=9001, name='Вика', pos=[-70, 10, 125], ang=[0, -80], busy=True)
    B.settle(8)
    B.shot('9_three_talks')
    ms0 = B.call(cmd='status').get('frame_ms')
    for k in range(5):
        B.collab('puppet', peer=9003 + k, name=f'Гость {k + 1}', pos=[-200 + k * 100, 260, 100 + 30 * (k % 2)], ang=[0, -90 + (k - 2) * 15])
    look(B, [0, -260, 170], [8, 90], frames=60)
    shown = [p['name'] for p in B.st()['peers'] if (p.get('head') or {}).get('shown')]
    check(len(shown) == 8, f'eight heads at once: {shown}')
    picks = sorted({(p.get('head') or {}).get('pick') for p in B.st()['peers']})
    print(f'     faces: {picks}')
    B.settle(120)
    ms8 = B.call(cmd='status').get('frame_ms')
    print(f'     frame ms: one head {ms0}, eight heads {ms8}')
    B.shot('10_eight')
    # turning the heads off lets go of what was loaded; turning them on with eight people loads it all again,
    # the longest frame of that is what a person would feel
    B.call(cmd='settings', set={'peer_heads': False})
    B.settle(200)
    off = B.st().get('heads') or {}
    check(off.get('ready') == 0 and off.get('textures') == 0 and off.get('live') == 0, f'off: nothing kept: {off}')
    calm = off.get('worst_frame_ms')
    B.call(cmd='settings', set={'peer_heads': True})
    up = until('heads loaded again', lambda: (lambda h: h.get('loading') == 0 and h.get('ready', 0) >= len(set(p for p in picks if p)) and h)(B.st().get('heads') or {}), 30)
    B.settle(30)
    worst = (B.st().get('heads') or {}).get('worst_frame_ms')
    print(f'     longest frame, ms: heads off {calm}, while eight heads load {worst}; {up}')
    check(worst is not None and worst < 100, f'loading eight heads does not stall the editor: {worst} ms')

    # ---------------------------------------------------------------- game light (the map is dark)
    B.call(cmd='run', name='view.lit_game')
    look(B, [0, -150, 130], [3, 90], frames=60)
    B.shot('11_game_light')
    B.call(cmd='run', name='view.lit_game')
    B.settle(10)

    # ---------------------------------------------------------------- heads off: balls as before
    B.call(cmd='settings', set={'peer_heads': False})
    B.settle(10)
    check(until('balls', lambda: not head_of(B, 'Аня').get('shown'), 5) is not None, 'with the setting off A is a ball again')
    B.shot('12_off')
    B.call(cmd='settings', set={'peer_heads': True})
    check(until('heads back', lambda: head_of(B, 'Аня').get('shown'), 5) is not None, 'and a head when it is on')
    for k in range(7):
        B.collab('puppet', peer=9001 + k, remove=True)
    B.kill()
    B = None

    # ---------------------------------------------------------------- C without the heads folder
    os.environ['WF_HEADS'] = L.W + '/no_heads_here'
    C = Ed('c')
    del os.environ['WF_HEADS']
    C.join('Женя', srv.port)
    look(C, [0, -150, 130], [3, 90], frames=60)
    hc = until('C knows', lambda: head_of(C, 'Аня').get('lib') == 'missing' and head_of(C, 'Аня'), 10)
    check(bool(hc) and not hc.get('shown'), f'no heads folder: a ball, nothing breaks: {head_of(C, "Аня")}')
    C.shot('13_no_heads_folder')
    check(C.proc.poll() is None, 'C keeps running')
finally:
    for e in (A, B, C):
        if e:
            e.kill()
    if srv:
        srv.kill()
L.finish('collab_heads')
