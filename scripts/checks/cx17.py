"""Review #17: a structure turned by a non-quarter angle in the editor and saved replays (owner_edits.apply_text on the
generator output) to the very same brush texts, so its name still finds it after a regeneration.
Real input for the selection and the save; the turn goes through the port."""
import collections, json, os, sys
sys.path.insert(0, os.path.dirname(__file__))
from sb8lib import *
sys.path[:0] = [r'C:/Users/user/Desktop/gmod-server/maps_src/widows_field/gen']
import owner_edits as OE

e = Ed(sys.argv[1] if len(sys.argv) > 1 else 'cx17')


def hashes(text):
    out = collections.Counter()
    for name, raw in OE.split_top(text):
        if name in ('world', 'entity'):
            for a, b in OE.solid_spans(raw):
                out[OE.solid_key(OE.parse_block(raw[a:b].splitlines(), 0)[0])['hash']] += 1
    return out


try:
    e.wait_loaded()
    e.settle(20)
    if e.ui().get('tour'):
        e.key('Escape')
    p = e.call(cmd='list', expr='class=prop_static & model~barrel', limit=1)['entities'][0]
    o = p['origin']
    e.call(cmd='camera', pos=[o[0] - 190, o[1] - 190, o[2] + 120], ang=[22, 45])
    e.call(cmd='tool', name='move')
    e.settle(10)
    e.call(cmd='brush', op='clear')
    e.inp({'move': [250, 150]}, {'wait': 2}, {'key_down': 'Control'}, {'click': 'left'}, {'key_up': 'Control'}, frames=10)
    n = e.call(cmd='brush', op='info').get('selected', 0)
    check(n > 3, f'a structure selected: {n} brushes')
    e.call(cmd='brush', op='rotate', deg=17)
    e.settle(6)
    e.inp({'move': [600, 500]}, {'key_down': 'Control'}, {'key': 's'}, {'key_up': 'Control'}, frames=10)
    for _ in range(120):
        st = e.call(cmd='status')
        if not st.get('unsaved') and not st.get('job'):
            break
        e.settle(10)
    check(not st.get('unsaved'), 'saved')
finally:
    e.stop()

edited = open(W + '/edit/rp_widowsfield_a1.vmf', encoding='utf-8').read()
base = open(W + '/base/rp_widowsfield_a1.gen.vmf', encoding='utf-8').read()
data = json.load(open(W + '/owner_edits.json', encoding='utf-8'))
print('records:', collections.Counter(x['op'] for x in data['edits']))
out = OE.apply_text(base, data['edits'])[0]
he, ho = hashes(edited), hashes(out)
lost = sum((he - ho).values())
check(lost == 0, f'every brush of the edited copy is in the replay, text for text: {lost} differ of {sum(he.values())}')
print('ALL OK' if not FAILS else f'{len(FAILS)} FAILS: {FAILS}')
