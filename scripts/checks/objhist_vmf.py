"""The VMF a session saves is the same with the things' history on and off (WF_OBJHIST=0), byte for byte.

The same session of port commands runs twice on a fresh map from «Новая карта»: blocks drawn, moved, cut,
painted, deleted and brought back, a prop placed and moved, a road made, then saved. The two saved files are
compared whole.

    WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python objhist_vmf.py
"""
import difflib

import fixlib as F
from fixlib import check


def session(exe, tag, env):
    e = F.Ed(exe, tag, extra_env=env)
    try:
        e.new_map('vmfcmp', size='small')
        path = e.status().get('map')
        r = e.call(cmd='raycast', ground=True, **{'from': [0, 0, 6000]}, dir=[0, 0, -1])
        g = round(r['point'][2]) if r.get('hit') else 0
        a = e.call(cmd='brush', op='box', lo=[0, 0, g], hi=[256, 128, g + 128])['created']
        b = e.call(cmd='brush', op='box', lo=[400, 0, g], hi=[528, 128, g + 128])['created']
        e.call(cmd='brush', op='select', brush=a)
        e.call(cmd='brush', op='move', delta=[64, 0, 0])
        e.call(cmd='brush', op='select', brush=b)
        e.call(cmd='brush', op='move', delta=[0, 64, 16])
        e.call(cmd='brush', op='delete')
        e.call(cmd='undo')
        p = e.call(cmd='place', model='models/props_c17/oildrum001.mdl', pos=[-300, 0, g])['id']
        e.call(cmd='move', ids=[p], to=[-200, 40, g])
        e.call(cmd='shape', op='make', what='road', pts=[[-900, 700, g], [-300, 900, g], [300, 900, g]], width=192)
        e.call(cmd='save')
        F.until(lambda: not e.status().get('unsaved'), 30)
        st = e.try_call(cmd='objhist', op='stats')
        return open(path, 'rb').read(), st
    finally:
        e.stop()


exe = F.setup()
off, st_off = session(exe, 'vmf_off', {'WF_OBJHIST': '0'})
on, st_on = session(exe, 'vmf_on', {})
print('history off:', st_off[1].get('things') if st_off[0] else st_off, ' on:', st_on[1].get('things') if st_on[0] else st_on)
check(st_on[0] and st_on[1]['things'] > 0 and st_off[0] and st_off[1]['things'] == 0, 'the history recorded in one run and not in the other')
if off != on:
    d = list(difflib.unified_diff(off.decode('utf-8', 'replace').splitlines(), on.decode('utf-8', 'replace').splitlines(), lineterm='', n=0))
    print('\n'.join(d[:40]))
check(off == on, f'the saved VMF is the same byte for byte ({len(on)} bytes)')
F.finish()
