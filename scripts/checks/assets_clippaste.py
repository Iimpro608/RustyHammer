"""A picture from the clipboard as an own texture, through real input:
- what the clipboard holds is looked at first; only plain text (or nothing) can be put back faithfully, so only then
  the real clipboard is used: a test picture is put there (kept out of the clipboard history). Otherwise the editor
  reads a stand-in file (WF_CLIPBOARD_FILE) in place of the clipboard: every key press and click is the same, only
  the system clipboard's own decoding is not exercised — the report says which;
- a wall face picked by a click, Ctrl+V: the card «Своя текстура из картинки» opens with the picture's size,
  «Создать» lays the material on the face; the VTF read back by an independent reader is the picture;
- Ctrl+C on a thing of the map, then Ctrl+V: the thing is pasted, no card (the picture is older than the copy);
  a picture put after it wins again;
- Ctrl+V with the catalogue's search field in focus opens no card;
- «Вставить из буфера» in the face card opens the card too; with nothing pictorial the editor says so;
- save → reopen: the face keeps the texture, nothing missing. The clipboard is put back as it was.
Usage: assets_clippaste.py"""
import ctypes, json, os, shutil, sys, time
from ctypes import wintypes

sys.path.insert(0, os.path.dirname(__file__))
from assetslib import *  # noqa
import vtfread

tag = 'clippaste'
install_copy()
for d in (W + '/clip', W + '/out', W + '/autosave', W + '/lad'):
    shutil.rmtree(d, ignore_errors=True)
LIB = {'WF_LIBRARY': W + '/clip/packs'}
vmf = make_map('rhclip')
PW, PH = 96, 64


def tile(x, y):
    return (30 + (x * 5) % 200, 60 + (y * 3) % 150, 200 - (x + y) % 120)


pic_file = png(f'{FILES}/clip_test.png', PW, PH, tile)

# ------------------------------------------------------------------------------------------ the system clipboard
u32 = ctypes.WinDLL('user32', use_last_error=True)
k32 = ctypes.WinDLL('kernel32', use_last_error=True)
u32.OpenClipboard.argtypes = [wintypes.HWND]
u32.GetClipboardData.restype = wintypes.HANDLE
u32.GetClipboardData.argtypes = [wintypes.UINT]
u32.SetClipboardData.restype = wintypes.HANDLE
u32.SetClipboardData.argtypes = [wintypes.UINT, wintypes.HANDLE]
u32.EnumClipboardFormats.argtypes = [wintypes.UINT]
u32.RegisterClipboardFormatW.argtypes = [wintypes.LPCWSTR]
u32.GetClipboardSequenceNumber.restype = wintypes.DWORD
k32.GlobalAlloc.restype = wintypes.HGLOBAL
k32.GlobalAlloc.argtypes = [wintypes.UINT, ctypes.c_size_t]
k32.GlobalLock.restype = ctypes.c_void_p
k32.GlobalLock.argtypes = [wintypes.HGLOBAL]
k32.GlobalUnlock.argtypes = [wintypes.HGLOBAL]
k32.GlobalSize.restype = ctypes.c_size_t
k32.GlobalSize.argtypes = [wintypes.HGLOBAL]
CF_UNICODETEXT, CF_DIB = 13, 8
# plain text and what Windows makes from it on its own
TEXTISH = {1, 7, 13, 16}


class Opened:
    def __enter__(self):
        for _ in range(100):
            if u32.OpenClipboard(None):
                return self
            time.sleep(0.02)
        raise RuntimeError('the clipboard is held by another program')

    def __exit__(self, *a):
        u32.CloseClipboard()


def formats():
    with Opened():
        out, f = [], 0
        while True:
            f = u32.EnumClipboardFormats(f)
            if not f:
                return out
            out.append(f)


def get_text():
    with Opened():
        h = u32.GetClipboardData(CF_UNICODETEXT)
        if not h:
            return None
        p = k32.GlobalLock(h)
        try:
            return ctypes.wstring_at(p)
        finally:
            k32.GlobalUnlock(h)


def put(fmt, data):
    h = k32.GlobalAlloc(0x0002, len(data))
    p = k32.GlobalLock(h)
    ctypes.memmove(p, data, len(data))
    k32.GlobalUnlock(h)
    if not u32.SetClipboardData(fmt, h):
        raise RuntimeError(f'SetClipboardData {fmt} failed')


def keep_out_of_history():
    for name in ('ExcludeClipboardContentFromMonitorProcessing', 'CanIncludeInClipboardHistory'):
        put(u32.RegisterClipboardFormatW(name), b'\0\0\0\0')


def set_picture():
    """A 24-bit bottom-up DIB of the test picture."""
    stride = (PW * 3 + 3) & ~3
    rows = []
    for y in range(PH - 1, -1, -1):
        r = bytearray()
        for x in range(PW):
            cr, cg, cb = tile(x, y)
            r += bytes((cb, cg, cr))
        rows.append(bytes(r) + b'\0' * (stride - PW * 3))
    head = struct.pack('<IiiHHIIiiII', 40, PW, PH, 1, 24, 0, stride * PH, 2835, 2835, 0, 0)
    with Opened():
        u32.EmptyClipboard()
        put(CF_DIB, head + b''.join(rows))
        keep_out_of_history()


def set_text(t):
    with Opened():
        u32.EmptyClipboard()
        if t is not None:
            put(CF_UNICODETEXT, (t + '\0').encode('utf-16-le'))
            keep_out_of_history()


# WF_CHECK_NO_CLIPBOARD=1: a shared machine, the system clipboard is not even looked at
OFF = os.environ.get('WF_CHECK_NO_CLIPBOARD') == '1'
saved_formats = [] if OFF else formats()
REAL = not OFF and set(saved_formats) <= TEXTISH
saved_text = get_text() if REAL else None
STAND_IN = W + '/clip/clipboard.png'
print(f'clipboard holds formats {saved_formats}: ' + ('plain text or nothing — the real clipboard is used and put back' if REAL else 'something that cannot be put back faithfully — the system clipboard is NOT touched; the editor reads a stand-in file in its place'), flush=True)
if not REAL:
    LIB['WF_CLIPBOARD_FILE'] = STAND_IN

    def set_picture():
        os.makedirs(os.path.dirname(STAND_IN), exist_ok=True)
        tmp = STAND_IN + '.tmp'
        shutil.copyfile(pic_file, tmp)
        os.replace(tmp, STAND_IN)
        time.sleep(0.05)

    def set_text(t):
        if os.path.exists(STAND_IN):
            os.remove(STAND_IN)


def wait(pred, what, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = pred()
        if v:
            return v
        time.sleep(0.25)
    raise RuntimeError(f'timed out: {what}')


def pick_face(ed, pos, ang):
    ed.call(cmd='camera', pos=pos, ang=ang)
    ed.settle(6)
    v = ed.view()
    c = [(v[0] + v[2]) / 2, (v[1] + v[3]) / 2]
    ed.inp({'move': c}, frames=3)
    ed.inp({'click_at': c}, frames=4)
    return ed.call(cmd='face', op='info')


def face_mat(ed):
    return (ed.call(cmd='face', op='info').get('material') or '').lower()


def cards(ed):
    return ed.assets(op='state')['cards']


def paste_picture(ed, how):
    """The picture into the editor by Ctrl+V or the button."""
    set_picture()
    try:
        ed.ctrl('v', frames=8) if how == 'key' else ed.click('mat:paste_picture', frames=8)
        return wait(lambda: cards(ed), 'the card from the clipboard', 20)
    finally:
        set_text(saved_text)


ed = Ed(tag, args=[vmf], extra_env=LIB)
try:
    ed.wait_loaded()
    ed.key('g', frames=6)
    fi = pick_face(ed, [120, 256, 128], [0, 0])
    check(fi.get('selected') == 1, 'a wall face is picked')
    undo0 = ed.call(cmd='status')['undo']
    c = paste_picture(ed, 'key')
    card = c[0]
    check(card['size'] == [PW, PH] and not card['alpha'] and card['title'] == 'Картинка из буфера', f'the card knows the pasted picture: {card}')
    ed.settle(6)
    ed.shot('1_card')
    ed.click('card:create', frames=6)
    mat = wait(lambda: (lambda f: f if f.startswith('mytex_') else None)(face_mat(ed)), 'the face takes the pasted picture')
    check(mat.endswith('/kartinka_iz_bufera'), f'the picked face has it at once: {mat}')
    check(ed.call(cmd='status')['undo'] == undo0 + 1, 'one undo step')
    mine = next(p for p in ed.assets(op='packs')['packs'] if p['id'] == 'my_textures')
    hd, rows = vtfread.read(f'{mine["dir"]}/materials/{mat}.vtf')
    check((hd['w'], hd['h']) == (128, 64), f'96×64 became 128×64: {hd["w"]}×{hd["h"]}')
    want = vtfread.grid([[tile(x * PW // hd['w'], y * PH // hd['h']) for x in range(hd['w'])] for y in range(hd['h'])])
    err = max(abs(a[k] - b[k]) for a, b in zip(want, vtfread.grid(rows)) for k in range(3))
    check(err < 24, f'the texture is the pasted picture (worst channel off by {err:.1f})')
    ed.key('Escape', frames=4)
    ed.settle(8)
    ed.shot('2_on_wall')

    # the editor's own copy is newer than the picture: Ctrl+V pastes the thing
    set_picture()
    try:
        ed.call(cmd='select', ids=[101])
        ed.settle(4)
        ed.ctrl('c', frames=6)
        n0 = len(ed.call(cmd='list', **{'class': 'light'})['entities'])
        ed.ctrl('v', frames=10)
        time.sleep(1)
        check(len(ed.call(cmd='list', **{'class': 'light'})['entities']) == n0 + 1 and not cards(ed), 'after Ctrl+C in the editor, Ctrl+V pastes the copied thing, not the older picture')
        # a picture copied after that is newer than the editor's copy: Ctrl+V takes it
        time.sleep(0.1)
        set_picture()
        ed.key('Escape', frames=4)
        ed.ctrl('v', frames=10)
        c = wait(lambda: cards(ed), 'the card from the newer picture', 20)
        check(len(c) == 1 and len(ed.call(cmd='list', **{'class': 'light'})['entities']) == n0 + 1, 'a picture copied after the editor\'s copy wins over it')
        ed.assets(op='cancel')
    finally:
        set_text(saved_text)
    ed.key('Escape', frames=4)
    ed.call(cmd='select', ids=[])
    # a text field in focus: Ctrl+V is the field's
    ed.click('seg:Вещи', frames=6)
    ed.click('seg:Каталог', frames=6)
    r = ed.wait_rect('cat:search')
    set_picture()
    try:
        ed.click_at((r[0] + r[2]) / 2, (r[1] + r[3]) / 2, frames=4)
        ed.ctrl('v', frames=10)
        time.sleep(1)
        check(not cards(ed), 'Ctrl+V in the search field opens no card')
    finally:
        set_text(saved_text)
    ed.key('Escape', frames=4)

    # the button in the face card
    ed.key('g', frames=6)
    pick_face(ed, [400, 256, 128], [0, 180])
    ed.click('face:browse', frames=8)
    ed.wait_rect('mat:paste_picture')
    c = paste_picture(ed, 'button')
    check(len(c) == 1 and c[0]['size'] == [PW, PH], f'«Вставить из буфера» opens the card: {c}')
    ed.settle(6)
    ed.shot('3_button_card')
    ed.assets(op='cancel')
    try:
        set_text('просто текст')
        ed.click('mat:paste_picture', frames=8)
        time.sleep(1)
        last = wait(lambda: ed.call(cmd='ui').get('toast'), 'the word in the status line', 10) or ''
        check(not cards(ed) and 'нет картинки' in last, f'plain text in the clipboard: the editor says there is no picture: {last}')
    finally:
        set_text(saved_text)
    ed.key('Escape', frames=4)
    ed.key('Escape', frames=4)
    ed.ctrl('s', frames=10)
    wait(lambda: ed.unsaved() is False, 'saved')
finally:
    ed.stop()
    if REAL:
        set_text(saved_text)
        check(get_text() == saved_text and set(formats()) <= TEXTISH, 'the clipboard holds what it held before')
    elif not OFF:
        check(formats() == saved_formats, 'the system clipboard was not touched')

ed = Ed(tag + 'r', args=[vmf], extra_env=LIB)
try:
    ed.wait_loaded()
    st = ed.assets(op='state')
    check(not st['missing'] and f'materials/{mat}.vtf' in st['pack'], f'reopened: the pasted texture is there and goes into the build: {st["missing"]}')
    ed.call(cmd='camera', pos=[120, 256, 128], ang=[0, 0])
    ed.settle(12)
    ed.shot('4_reopened')
finally:
    ed.stop()
finish()
