"""Model catalogue for wfedit, from the same sources and categories as the Hammer palette
(build_hammer/tools/wf_palette.py). Only reads; writes one JSON file.

usage: python wf_export.py <out.json> [build_hammer/tools]
"""
import json
import sys
from pathlib import Path

# the program passes the folder; the fallback is the layout of the source tree
TOOLS = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(__file__).resolve().parents[4] / 'maps_src/widows_field/build_hammer/tools'
sys.path.insert(0, str(TOOLS))

import wf_palette as P  # noqa: E402
from check_mounts import filesystem  # noqa: E402


def main():
    out = Path(sys.argv[1])
    items, missing = P.collect(filesystem())
    labels = dict([(c, l) for c, l, _ in P.CATS + P.BAN] + [P.OTHER, ('sky', 'Для 3D-неба')])
    packs = dict(P.PACKS)
    rows = []
    for it in items:
        rows.append(dict(
            path=it['path'], pack=it['pack'], pack_title=packs.get(it['pack'], it['pack']),
            cat=it['cat'], cat_label=labels.get(it['cat'], it['cat']),
            banned=it['cat'].startswith('ban'), static=bool(it['static']),
            lo=list(it['lo']), hi=list(it['hi'])))
    cats = [dict(code=c, label=l) for c, l, _ in P.CATS] + [dict(code=P.OTHER[0], label=P.OTHER[1])]
    bans = [dict(code=c, label=l) for c, l, _ in P.BAN]
    tmp = out.with_suffix('.tmp')
    tmp.write_text(json.dumps(dict(items=rows, cats=cats, bans=bans, missing=missing), ensure_ascii=False), encoding='utf-8')
    tmp.replace(out)
    print(f'{len(rows)} models, {len(missing)} not found')


if __name__ == '__main__':
    main()
